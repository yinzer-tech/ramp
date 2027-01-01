/* Stands in for a Miyoo Mini's own libraries and screen driver in test/mini.
 * It draws into an ordinary file at /dev/fb0 and lets sound pass at the speed
 * it would be played. */
#define _GNU_SOURCE
#include <dlfcn.h>
#include <fcntl.h>
#include <linux/fb.h>
#include <stdarg.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/ioctl.h>
#include <sys/mman.h>
#include <time.h>
#include <unistd.h>

#define WIDTH 640
#define HEIGHT 480
#define SCREEN 0x20000000u

/* The real gfx and ao need functions from common without saying so: they only
 * load after it. */
#ifdef LIB_common
void CamOsUsSleep(uint32_t us) { usleep(us); }
#elif defined(LIB_gfx) || defined(LIB_ao)
extern void CamOsUsSleep(uint32_t us);
void (*const needed)(uint32_t) = CamOsUsSleep;
#endif

static unsigned shown;

int ioctl(int fd, unsigned long request, ...) {
	static int (*real)(int, unsigned long, void *);
	va_list args;
	va_start(args, request);
	void *value = va_arg(args, void *);
	va_end(args);
	struct fb_var_screeninfo *var = value;
	struct fb_fix_screeninfo *fix = value;
	switch (request) {
	case FBIOGET_VSCREENINFO:
		memset(var, 0, sizeof *var);
		var->xres = var->xres_virtual = WIDTH;
		var->yres = HEIGHT;
		var->yres_virtual = HEIGHT * 3;
		var->yoffset = shown;
		var->bits_per_pixel = 32;
		return 0;
	case FBIOGET_FSCREENINFO:
		memset(fix, 0, sizeof *fix);
		fix->smem_start = SCREEN;
		fix->smem_len = WIDTH * HEIGHT * 4 * 3;
		fix->line_length = WIDTH * 4;
		return 0;
	case FBIOPAN_DISPLAY: {
		shown = var->yoffset;
		FILE *page = fopen("/tmp/shown", "w");
		fprintf(page, "%u", shown / HEIGHT);
		fclose(page);
		return 0;
	}
	case FBIOPUT_VSCREENINFO:
		return 0;
	}
	if (!real) real = dlsym(RTLD_NEXT, "ioctl");
	return real(fd, request, value);
}

typedef struct { int32_t x, y; uint32_t w, h; } rect;
typedef struct { uint64_t at; int32_t format; uint32_t w, h, stride; } surface;

int MI_SYS_Init(void) { return 0; }
int MI_SYS_Exit(void) { return 0; }
int MI_SYS_MMA_Alloc(uint8_t *heap, uint32_t size, uint64_t *at) {
	void *memory = aligned_alloc(4096, size);
	*at = (uintptr_t)memory;
	return !memory;
}
int MI_SYS_MMA_Free(uint64_t at) { free((void *)(uintptr_t)at); return 0; }
int MI_SYS_Mmap(uint64_t at, uint32_t size, void **memory, uint8_t cached) { *memory = (void *)(uintptr_t)at; return 0; }
int MI_SYS_Munmap(void *memory, uint32_t size) { return 0; }
int MI_SYS_FlushInvCache(void *memory, uint32_t size) { return (uintptr_t)memory % 4096 || size % 4096; }
int MI_GFX_Open(void) { return 0; }
int MI_GFX_Close(void) { return 0; }
int MI_GFX_WaitAllDone(uint8_t all, uint16_t fence) { return 0; }

int MI_GFX_BitBlit(surface *from, rect *in, surface *to, rect *out, void *how, uint16_t *fence) {
	static uint8_t *screen;
	if (!screen) {
		int fd = open("/dev/fb0", O_RDWR);
		screen = mmap(NULL, WIDTH * HEIGHT * 4 * 3, PROT_READ | PROT_WRITE, MAP_SHARED, fd, 0);
	}
	if (out->x < 0 || out->y < 0 || out->x + out->w > to->w || out->y + out->h > to->h) return -1;
	uint8_t *page = screen + (to->at - SCREEN);
	for (uint32_t y = 0; y < out->h; y++)
		for (uint32_t x = 0; x < out->w; x++) {
			const uint8_t *row = (uint8_t *)(uintptr_t)from->at + (in->y + y * in->h / out->h) * from->stride;
			uint32_t at = in->x + x * in->w / out->w, c;
			if (from->format == 6) {
				uint32_t s = ((const uint16_t *)row)[at];
				c = (s >> 11) << 19 | ((s >> 5) & 63) << 10 | (s & 31) << 3;
			} else
				c = ((const uint32_t *)row)[at];
			((uint32_t *)(page + (out->y + out->h - 1 - y) * to->stride))[out->x + out->w - 1 - x] = 0xFF000000 | c;
		}
	*fence = 1;
	FILE *used = fopen("/tmp/blitted", "w");
	fclose(used);
	return 0;
}

static double ends;
static double now(void) {
	struct timespec t;
	clock_gettime(CLOCK_MONOTONIC, &t);
	return t.tv_sec + t.tv_nsec / 1e9;
}
int MI_AO_SetPubAttr(int d, int32_t *how) { return how[0] != 48000 || how[3] != 1; }
int MI_AO_Enable(int d) { return 0; }
int MI_AO_Disable(int d) { return 0; }
int MI_AO_EnableChn(int d, int c) { return 0; }
int MI_AO_DisableChn(int d, int c) { return 0; }
int MI_AO_ClearChnBuf(int d, int c) { ends = 0; return 0; }
int MI_AO_QueryChnStat(int d, int c, uint32_t *state) {
	double left = ends - now();
	state[2] = left > 0 ? left * 192000 : 0;
	return 0;
}
int MI_AO_SendFrame(int d, int c, uint32_t *frame, int ms) {
	/* Two numbers, 16 pointers, a time of 8 bytes, a number, then the length. */
	uint32_t length = frame[2 + 16 + 2 + 1];
	if (ends < now()) ends = now();
	ends += length / 192000.0;
	FILE *sound = fopen("/tmp/sound", "a");
	fprintf(sound, "%u\n", length);
	fclose(sound);
	return 0;
}
int MI_AO_SetVolume(int d, int db) {
	FILE *volume = fopen("/tmp/loudness", "w");
	fprintf(volume, "%d", db);
	fclose(volume);
	return 0;
}
int MI_AO_SetMute(int d, uint8_t on) { return 0; }
