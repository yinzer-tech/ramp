/* RetroArch's picture on the Miyoo Mini family and the A30. Built in place of
 * gfx/drivers/omap_gfx.c, whose hardware no Miyoo has.
 *
 * The screen is /dev/fb0, mounted upside down, with room for several pages.
 * The chip's 2D engine scales and turns the picture. It is reached through the
 * libraries on the handheld itself, opened at run time; the declarations below
 * are only as much of their interface as is used here. Without them the
 * processor does the work.
 *
 * The A30's is mounted on its side, and has no such engine.
 *
 * Copyright (C) 2026 Yinzer Tech. GPL version 3 or later, like RetroArch. */

#include <dlfcn.h>
#include <fcntl.h>
#include <linux/fb.h>
#include <stdint.h>
#include <stdlib.h>
#include <string.h>
#include <sys/ioctl.h>
#include <sys/mman.h>
#include <unistd.h>

#ifdef HAVE_CONFIG_H
#include "../../config.h"
#endif
#ifdef HAVE_MENU
#include "../../menu/menu_driver.h"
#endif
#include "../../configuration.h"
#include "../../retroarch.h"
#include "../../verbosity.h"
#include "../font_driver.h"
#include "../video_driver.h"

#define MAX_PAGES 3
#define WHOLE_PAGES(n) (((n) + 4095) & ~4095u)

enum { RGB565 = 6, ARGB8888 = 11 }; /* the engine's numbers for them */
enum { BLEND_ONE = 1, TURN_180 = 2 };

typedef struct { int32_t x, y; uint32_t width, height; } rect_t;
typedef struct { uint64_t address; int32_t format; uint32_t width, height, stride; } surface_t;
typedef struct { uint8_t on; int32_t op, format; uint32_t from, to; } color_key_t;
typedef struct
{
   rect_t clip;
   color_key_t source_key, target_key;
   int32_t source_blend, target_blend, mirror, turn, flags;
   uint32_t source_color, target_color;
} blit_t;

typedef struct
{
   int32_t (*sys_init)(void);
   int32_t (*sys_exit)(void);
   int32_t (*alloc)(uint8_t *heap, uint32_t size, uint64_t *address);
   int32_t (*release)(uint64_t address);
   int32_t (*map)(uint64_t address, uint32_t size, void **memory, uint8_t cached);
   int32_t (*unmap)(void *memory, uint32_t size);
   int32_t (*flush)(void *memory, uint32_t size);
   int32_t (*open)(void);
   int32_t (*close)(void);
   int32_t (*blit)(surface_t *, rect_t *, surface_t *, rect_t *, blit_t *, uint16_t *fence);
   int32_t (*wait)(uint8_t all, uint16_t fence);
} engine_t;

/* A picture on its way to the screen, where the engine can read it. */
typedef struct
{
   uint8_t *memory;
   uint64_t address;
   uint32_t size;
   uint32_t width, height, stride;
   bool rgb32;
} picture_t;

typedef struct
{
   int fd;
   struct fb_var_screeninfo var;
   struct fb_fix_screeninfo fix;
   uint8_t *screen;
   unsigned pages, page;
   /* As the player sees it. */
   unsigned width, height;
   bool sideways;

   engine_t engine;
   bool has_engine;

   picture_t game, menu;
   bool rgb32;
   bool menu_on;
   /* Where the last picture went, and how many pages still show older edges. */
   rect_t shown;
   unsigned stale;

   struct video_viewport vp;
   bool keep_aspect, resize;

   const font_renderer_driver_t *font_driver;
   void *font;
} mini_t;

/* --- The 2D engine ------------------------------------------------------- */

static void *library(const char *name)
{
   char path[64];
   void *lib;
   snprintf(path, sizeof(path), "/config/lib/%s", name);
   lib = dlopen(path, RTLD_NOW | RTLD_GLOBAL);
   if (!lib)
      lib = dlopen(name, RTLD_NOW | RTLD_GLOBAL);
   if (!lib)
      RARCH_WARN("[Mini] %s\n", dlerror());
   return lib;
}

static bool engine_open(engine_t *e)
{
   bool all  = true;
   /* gfx needs functions from common, without saying so itself. */
   void *sys = library("libmi_common.so") ? library("libmi_sys.so") : NULL;
   void *gfx = sys ? library("libmi_gfx.so") : NULL;
   if (!gfx)
      return false;
#define FIND(field, lib, name) all = (*(void**)&e->field = dlsym(lib, name)) && all
   FIND(sys_init, sys, "MI_SYS_Init");
   FIND(sys_exit, sys, "MI_SYS_Exit");
   FIND(alloc,    sys, "MI_SYS_MMA_Alloc");
   FIND(release,  sys, "MI_SYS_MMA_Free");
   FIND(map,      sys, "MI_SYS_Mmap");
   FIND(unmap,    sys, "MI_SYS_Munmap");
   FIND(flush,    sys, "MI_SYS_FlushInvCache");
   FIND(open,     gfx, "MI_GFX_Open");
   FIND(close,    gfx, "MI_GFX_Close");
   FIND(blit,     gfx, "MI_GFX_BitBlit");
   FIND(wait,     gfx, "MI_GFX_WaitAllDone");
#undef FIND
   if (!all || e->sys_init())
      return false;
   if (e->open())
   {
      e->sys_exit();
      return false;
   }
   return true;
}

/* --- Pictures ------------------------------------------------------------ */

static void picture_free(mini_t *m, picture_t *p)
{
   if (p->address)
   {
      m->engine.unmap(p->memory, p->size);
      m->engine.release(p->address);
   }
   else
      free(p->memory);
   memset(p, 0, sizeof(*p));
}

static bool picture_size(mini_t *m, picture_t *p, unsigned width, unsigned height, bool rgb32)
{
   uint32_t stride = (width * (rgb32 ? 4 : 2) + 15) & ~15u;
   uint32_t size   = WHOLE_PAGES(stride * height);
   if (size > p->size)
   {
      picture_free(m, p);
      if (m->has_engine)
      {
         void *memory = NULL;
         if (m->engine.alloc(NULL, size, &p->address))
            p->address = 0;
         else if (m->engine.map(p->address, size, &memory, 1))
         {
            m->engine.release(p->address);
            p->address = 0;
         }
         p->memory = (uint8_t*)memory;
      }
      if (!p->address && !(p->memory = (uint8_t*)malloc(size)))
         return false;
      p->size = size;
   }
   p->width  = width;
   p->height = height;
   p->stride = stride;
   p->rgb32  = rgb32;
   return true;
}

/* Where a point that the player sees is in a page. */
static uint32_t *point(mini_t *m, uint8_t *page, int x, int y)
{
   if (m->sideways)
      return (uint32_t*)(page + (m->width - 1 - x) * m->fix.line_length) + y;
   return (uint32_t*)(page + (m->height - 1 - y) * m->fix.line_length) + m->width - 1 - x;
}

static uint32_t from_rgb565(uint32_t s)
{
   uint32_t r = s >> 11, g = (s >> 5) & 63, b = s & 31;
   return (r << 3 | r >> 2) << 16 | (g << 2 | g >> 4) << 8 | (b << 3 | b >> 2);
}

/* One column of the picture is one line of the screen's memory. That memory is
 * slow to reach in small pieces, so each line is made elsewhere first. */
static void put_sideways(mini_t *m, const picture_t *p, const rect_t *to, uint8_t *page)
{
   uint32_t line[1024], last = ~0u;
   int x, y;
   if (to->height > sizeof(line) / sizeof(line[0]))
      return;
   for (x = to->width - 1; x >= 0; x--)
   {
      uint32_t at = x * p->width / to->width;
      if (at != last)
         for (y = 0; y < (int)to->height; y++)
         {
            const uint8_t *from = p->memory + (y * p->height / to->height) * p->stride;
            line[y] = 0xFF000000 | (p->rgb32 ? ((const uint32_t*)from)[at] : from_rgb565(((const uint16_t*)from)[at]));
         }
      last = at;
      memcpy(point(m, page, to->x + x, to->y), line, to->height * 4);
   }
}

static void put_by_processor(mini_t *m, const picture_t *p, const rect_t *to, uint8_t *page)
{
   int x, y;
   if (m->sideways)
   {
      put_sideways(m, p, to, page);
      return;
   }
   for (y = 0; y < (int)to->height; y++)
   {
      const uint8_t *from = p->memory + (y * p->height / to->height) * p->stride;
      uint32_t *out       = point(m, page, to->x, to->y + y);
      for (x = 0; x < (int)to->width; x++)
      {
         uint32_t at = x * p->width / to->width;
         *out-- = 0xFF000000 | (p->rgb32 ? ((const uint32_t*)from)[at] : from_rgb565(((const uint16_t*)from)[at]));
      }
   }
}

/* Draw a picture into the page that is not being shown. */
static void put(mini_t *m, picture_t *p, const rect_t *to)
{
   uint32_t start = m->page * m->var.yres * m->fix.line_length;
   uint8_t *page  = m->screen + start;

   if (memcmp(to, &m->shown, sizeof(*to)))
   {
      m->shown = *to;
      m->stale = m->pages;
   }
   if (m->stale)
   {
      memset(page, 0, m->var.yres * m->fix.line_length);
      m->stale--;
   }

   if (p->address)
   {
      uint16_t fence   = 0;
      surface_t source = { p->address, p->rgb32 ? ARGB8888 : RGB565, p->width, p->height, p->stride };
      surface_t target = { m->fix.smem_start + start, ARGB8888, m->var.xres, m->var.yres, m->fix.line_length };
      rect_t from      = { 0, 0, p->width, p->height };
      rect_t turned    = *to;
      blit_t how;
      turned.x = m->var.xres - to->x - to->width;
      turned.y = m->var.yres - to->y - to->height;
      memset(&how, 0, sizeof(how));
      how.source_blend = BLEND_ONE;
      how.turn         = TURN_180;
      m->engine.flush(p->memory, WHOLE_PAGES(p->stride * p->height));
      if (!m->engine.blit(&source, &from, &target, &turned, &how, &fence))
      {
         m->engine.wait(0, fence);
         return;
      }
   }
   put_by_processor(m, p, to, page);
}

static void show(mini_t *m)
{
   m->var.yoffset = m->page * m->var.yres;
   if (ioctl(m->fd, FBIOPAN_DISPLAY, &m->var) < 0)
      ioctl(m->fd, FBIOPUT_VSCREENINFO, &m->var);
   m->page = (m->page + 1) % m->pages;
}

/* Messages, white on a dark strip so they can be read over any game. */
static void write_message(mini_t *m, const char *msg)
{
   const struct font_atlas *atlas;
   uint8_t *page   = m->screen + m->page * m->var.yres * m->fix.line_length;
   int line        = m->height / 16;
   int left        = m->width / 32;
   int base        = m->height - line / 2;
   int right       = m->width - left;
   int x, y;
   if (!m->font)
      return;
   for (x = 0; x < (int)m->width; x++)
      for (y = base - line; y < (int)m->height; y++)
         *point(m, page, x, y) = 0xFF101010;
   m->stale = m->pages;
   atlas    = m->font_driver->get_atlas(m->font);
   for (; *msg && left < right; msg++)
   {
      const struct font_glyph *g = m->font_driver->get_glyph(m->font, (uint8_t)*msg);
      if (!g)
         continue;
      for (y = 0; y < (int)g->height; y++)
      {
         const uint8_t *from = atlas->buffer + (g->atlas_offset_y + y) * atlas->width + g->atlas_offset_x;
         int to_y = base + g->draw_offset_y + y;
         if (to_y < 0 || to_y >= (int)m->height)
            continue;
         for (x = 0; x < (int)g->width; x++)
         {
            int to_x = left + g->draw_offset_x + x;
            if (from[x] > 0x10 && to_x >= 0 && to_x < (int)m->width)
               *point(m, page, to_x, to_y) = 0xFF000000 | from[x] * 0x010101u;
         }
      }
      left += g->advance_x;
   }
}

/* --- What RetroArch calls ------------------------------------------------ */

static void mini_free(void *data)
{
   mini_t *m = (mini_t*)data;
   if (!m)
      return;
   if (m->font)
      m->font_driver->free(m->font);
   picture_free(m, &m->game);
   picture_free(m, &m->menu);
   if (m->has_engine)
   {
      m->engine.close();
      m->engine.sys_exit();
   }
   if (m->screen)
   {
      /* Leave the first page showing, black, for whoever draws next. */
      memset(m->screen, 0, m->var.yres * m->fix.line_length);
      m->page = 0;
      show(m);
      munmap(m->screen, m->fix.smem_len);
   }
   if (m->fd >= 0)
      close(m->fd);
   free(m);
}

static void *mini_init(const video_info_t *video, input_driver_t **input, void **input_data)
{
   settings_t *settings = config_get_ptr();
   mini_t *m            = (mini_t*)calloc(1, sizeof(*m));
   if (!m)
      return NULL;

   if (     (m->fd = open("/dev/fb0", O_RDWR | O_CLOEXEC)) < 0
         || ioctl(m->fd, FBIOGET_VSCREENINFO, &m->var) < 0)
      goto fail;
   for (m->pages = MAX_PAGES; m->pages > 1; m->pages--)
   {
      m->var.yres_virtual = m->var.yres * m->pages;
      m->var.yoffset      = 0;
      if (!ioctl(m->fd, FBIOPUT_VSCREENINFO, &m->var))
         break;
   }
   if (     ioctl(m->fd, FBIOGET_VSCREENINFO, &m->var) < 0
         || ioctl(m->fd, FBIOGET_FSCREENINFO, &m->fix) < 0
         || m->var.bits_per_pixel != 32)
      goto fail;
   while (m->pages > 1 && (     m->pages * m->var.yres > m->var.yres_virtual
                             || m->pages * m->var.yres * m->fix.line_length > m->fix.smem_len))
      m->pages--;
   m->screen = (uint8_t*)mmap(NULL, m->fix.smem_len, PROT_READ | PROT_WRITE, MAP_SHARED, m->fd, 0);
   if (m->screen == MAP_FAILED)
   {
      m->screen = NULL;
      goto fail;
   }
   m->page       = m->pages > 1 ? 1 : 0;
   m->sideways   = m->var.yres > m->var.xres;
   m->width      = m->sideways ? m->var.yres : m->var.xres;
   m->height     = m->sideways ? m->var.xres : m->var.yres;
   m->has_engine = !m->sideways && engine_open(&m->engine);
   RARCH_LOG("[Mini] %ux%u, %u pages, scaled by the %s.\n", m->width, m->height,
         m->pages, m->has_engine ? "2D engine" : "processor");

   m->rgb32       = video->rgb32;
   m->keep_aspect = video->force_aspect;
   m->resize      = true;
   m->vp.full_width  = m->width;
   m->vp.full_height = m->height;
   video_driver_set_size(m->width, m->height);
   if (settings->bools.video_font_enable
         && !font_renderer_create_default(&m->font_driver, &m->font, NULL, m->height / 20))
      m->font = NULL;
   if (input && input_data)
      *input = NULL;
   return m;

fail:
   RARCH_ERR("[Mini] Can't use the screen.\n");
   mini_free(m);
   return NULL;
}

static bool mini_frame(void *data, const void *frame, unsigned width, unsigned height,
      uint64_t frame_count, unsigned pitch, const char *msg, video_frame_info_t *video_info)
{
   mini_t *m     = (mini_t*)data;
   picture_t *p  = &m->game;
   rect_t to;
   unsigned y;

#ifdef HAVE_MENU
   menu_driver_frame((video_info->menu_st_flags & MENU_ST_FLAG_ALIVE) ? true : false, video_info);
#endif
   if (m->resize)
   {
      m->resize = false;
      video_driver_update_viewport(&m->vp, false, m->keep_aspect);
   }
   if (frame && width && height)
   {
      if (!picture_size(m, p, width, height, m->rgb32))
         return false;
      for (y = 0; y < height; y++)
      {
         const uint8_t *from = (const uint8_t*)frame + y * pitch;
         uint8_t *out        = p->memory + y * p->stride;
         if (m->rgb32)
         {
            /* The screen takes a clear top byte to mean see-through. */
            unsigned x;
            for (x = 0; x < width; x++)
               ((uint32_t*)out)[x] = ((const uint32_t*)from)[x] | 0xFF000000;
         }
         else
            memcpy(out, from, width * 2);
      }
   }
   to.x      = m->vp.x;
   to.y      = m->vp.y;
   to.width  = m->vp.width;
   to.height = m->vp.height;
   if (m->menu_on && m->menu.memory)
   {
      p         = &m->menu;
      to.x      = to.y = 0;
      to.width  = m->width;
      to.height = m->height;
   }
   if (!p->memory || !to.width || !to.height)
      return true;
   put(m, p, &to);
   if (msg && *msg)
      write_message(m, msg);
   show(m);
   return true;
}

static void mini_set_nonblock_state(void *data, bool on, bool adaptive, unsigned interval) { }
static bool mini_alive(void *data) { return true; }
static bool mini_focus(void *data) { return true; }
static bool mini_suppress_screensaver(void *data, bool enable) { return false; }
static bool mini_has_windowed(void *data) { return false; }
static bool mini_set_shader(void *data, enum rarch_shader_type type, const char *path) { return false; }

static void mini_viewport_info(void *data, struct video_viewport *vp)
{
   *vp = ((mini_t*)data)->vp;
}

static float mini_get_refresh_rate(void *data) { return 60.0f; }

static void mini_apply_state_changes(void *data)
{
   ((mini_t*)data)->resize = true;
}

static void mini_set_aspect_ratio(void *data, unsigned index)
{
   mini_t *m      = (mini_t*)data;
   m->keep_aspect = true;
   m->resize      = true;
}

static void mini_set_texture_frame(void *data, const void *frame, bool rgb32,
      unsigned width, unsigned height, float alpha)
{
   mini_t *m = (mini_t*)data;
   unsigned x, y;
   if (!picture_size(m, &m->menu, width, height, rgb32))
      return;
   for (y = 0; y < height; y++)
   {
      uint8_t *out = m->menu.memory + y * m->menu.stride;
      if (rgb32)
      {
         const uint32_t *from = (const uint32_t*)frame + y * width;
         for (x = 0; x < width; x++)
            ((uint32_t*)out)[x] = from[x] | 0xFF000000;
      }
      else
      {
         /* Four bits each of red, green, blue and alpha. */
         const uint16_t *from = (const uint16_t*)frame + y * width;
         for (x = 0; x < width; x++)
            ((uint16_t*)out)[x] = (from[x] & 0xF000) | (from[x] & 0x0F00) >> 1 | (from[x] & 0x00F0) >> 3;
      }
   }
}

static void mini_set_texture_enable(void *data, bool on, bool full_screen)
{
   ((mini_t*)data)->menu_on = on;
}

static const video_poke_interface_t mini_poke = {
   .get_refresh_rate    = mini_get_refresh_rate,
   .set_aspect_ratio    = mini_set_aspect_ratio,
   .apply_state_changes = mini_apply_state_changes,
   .set_texture_frame   = mini_set_texture_frame,
   .set_texture_enable  = mini_set_texture_enable,
};

static void mini_get_poke_interface(void *data, const video_poke_interface_t **iface)
{
   *iface = &mini_poke;
}

video_driver_t video_omap = {
   .init                 = mini_init,
   .frame                = mini_frame,
   .set_nonblock_state   = mini_set_nonblock_state,
   .alive                = mini_alive,
   .focus                = mini_focus,
   .suppress_screensaver = mini_suppress_screensaver,
   .has_windowed         = mini_has_windowed,
   .set_shader           = mini_set_shader,
   .free                 = mini_free,
   .ident                = "mini",
   .viewport_info        = mini_viewport_info,
   .poke_interface       = mini_get_poke_interface,
};
