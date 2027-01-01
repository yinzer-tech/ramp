/* RetroArch's sound on the Miyoo Mini family and the A30. Built in place of
 * audio/drivers/oss.c, because stock has no OSS of its own.
 *
 * Sound goes to the chip through the handheld's own libmi_ao, opened at run
 * time; the declarations below are only as much of it as is used here. The A30
 * has ALSA instead, opened in the same way.
 *
 * Copyright (C) 2026 Yinzer Tech. GPL version 3 or later, like RetroArch. */

#include <dlfcn.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>

#ifdef HAVE_CONFIG_H
#include "../../config.h"
#endif
#include "../audio_driver.h"
#include "../../verbosity.h"

/* The loudness in decibels, kept here by Yinz. Opening the output forgets it. */
#define VOLUME "/tmp/yinz/volume"
#define STEREO 1
/* The most the library takes at once. */
#define MOST 8192

typedef struct
{
   int32_t rate, bits, work_mode, sound_mode;
   uint32_t frames, samples, codec_channels, channels;
   struct { int32_t format, clock; uint8_t sync; } i2s;
} attributes_t;

typedef struct
{
   int32_t bits, sound_mode;
   void *data[16];
   uint64_t time;
   uint32_t number, length, pool[2];
   void *recorded[16];
   uint32_t recorded_length;
} frame_t;

typedef struct { uint32_t total, free, busy; } state_t;

typedef struct
{
   int32_t (*set_attributes)(int32_t device, attributes_t *);
   int32_t (*enable)(int32_t device);
   int32_t (*disable)(int32_t device);
   int32_t (*enable_channel)(int32_t device, int32_t channel);
   int32_t (*disable_channel)(int32_t device, int32_t channel);
   int32_t (*send)(int32_t device, int32_t channel, frame_t *, int32_t ms);
   int32_t (*clear)(int32_t device, int32_t channel);
   int32_t (*query)(int32_t device, int32_t channel, state_t *);
   int32_t (*set_volume)(int32_t device, int32_t db);
   int32_t (*set_mute)(int32_t device, uint8_t on);

   /* ALSA, if there is a pcm. */
   void *pcm;
   int (*pcm_open)(void **pcm, const char *name, int stream, int mode);
   int (*pcm_set)(void *pcm, int format, int access, unsigned channels, unsigned rate, int resample, unsigned us);
   int (*pcm_get)(void *pcm, unsigned long *buffer, unsigned long *period);
   long (*pcm_write)(void *pcm, const void *data, unsigned long frames);
   long (*pcm_free)(void *pcm);
   int (*pcm_recover)(void *pcm, int error, int silent);
   int (*pcm_drop)(void *pcm);
   int (*pcm_prepare)(void *pcm);
   int (*pcm_close)(void *pcm);

   size_t size;          /* how much to keep waiting to be played, in bytes */
   unsigned bytes_a_second;
   bool nonblock, paused;
} mini_audio_t;

static bool find_all(mini_audio_t *a)
{
   bool all = true;
   void *ao;
   /* ao needs functions from both of these, without saying so itself. */
   if (!dlopen("/config/lib/libmi_common.so", RTLD_NOW | RTLD_GLOBAL))
      dlopen("libmi_common.so", RTLD_NOW | RTLD_GLOBAL);
   if (!dlopen("/config/lib/libmi_sys.so", RTLD_NOW | RTLD_GLOBAL))
      dlopen("libmi_sys.so", RTLD_NOW | RTLD_GLOBAL);
   if (!(ao = dlopen("/config/lib/libmi_ao.so", RTLD_NOW)) && !(ao = dlopen("libmi_ao.so", RTLD_NOW)))
   {
      RARCH_ERR("[Mini] %s\n", dlerror());
      return false;
   }
#define FIND(field, name) all = (*(void**)&a->field = dlsym(ao, name)) && all
   FIND(set_attributes,  "MI_AO_SetPubAttr");
   FIND(enable,          "MI_AO_Enable");
   FIND(disable,         "MI_AO_Disable");
   FIND(enable_channel,  "MI_AO_EnableChn");
   FIND(disable_channel, "MI_AO_DisableChn");
   FIND(send,            "MI_AO_SendFrame");
   FIND(clear,           "MI_AO_ClearChnBuf");
   FIND(query,           "MI_AO_QueryChnStat");
   FIND(set_volume,      "MI_AO_SetVolume");
   FIND(set_mute,        "MI_AO_SetMute");
#undef FIND
   return all;
}

/* Stock sets "default" up with its own loudness, which Yinz looks after. */
static bool open_alsa(mini_audio_t *a, unsigned rate, unsigned latency)
{
   enum { PLAYBACK = 0, S16_LE = 2, INTERLEAVED = 3 };
   bool all = true;
   unsigned long buffer, period;
   int error;
   void *lib = dlopen("libasound.so.2", RTLD_NOW);
   if (!lib)
      return false;
#define FIND(field, name) all = (*(void**)&a->field = dlsym(lib, name)) && all
   FIND(pcm_open,    "snd_pcm_open");
   FIND(pcm_set,     "snd_pcm_set_params");
   FIND(pcm_get,     "snd_pcm_get_params");
   FIND(pcm_write,   "snd_pcm_writei");
   FIND(pcm_free,    "snd_pcm_avail_update");
   FIND(pcm_recover, "snd_pcm_recover");
   FIND(pcm_drop,    "snd_pcm_drop");
   FIND(pcm_prepare, "snd_pcm_prepare");
   FIND(pcm_close,   "snd_pcm_close");
#undef FIND
   if (!all || (error = a->pcm_open(&a->pcm, "default", PLAYBACK, 0)) < 0)
   {
      RARCH_ERR("[Mini] Can't open ALSA: %d.\n", all ? error : 0);
      a->pcm = NULL;
      return false;
   }
   if (     (error = a->pcm_set(a->pcm, S16_LE, INTERLEAVED, 2, rate, 1, latency * 1000)) < 0
         || (error = a->pcm_get(a->pcm, &buffer, &period)) < 0)
   {
      RARCH_ERR("[Mini] ALSA won't play this: %d.\n", error);
      a->pcm_close(a->pcm);
      a->pcm = NULL;
      return false;
   }
   a->size = buffer * 4;
   return true;
}

static ssize_t write_alsa(mini_audio_t *a, const uint8_t *buf, size_t size)
{
   size_t done = 0;
   int failed  = 0;
   while (size - done >= 4)
   {
      size_t some = (size - done) / 4;
      long sent;
      if (a->nonblock)
      {
         long room = a->pcm_free(a->pcm);
         if (room >= 0 && (size_t)room < some)
            some = room;
         if (!some)
            break;
      }
      sent = a->pcm_write(a->pcm, buf + done, some);
      if (sent >= 0)
         done += sent * 4;
      /* It ran dry, or the handheld slept. Dropping a little beats hanging. */
      else if (a->pcm_recover(a->pcm, sent, 1) < 0 || ++failed > 3)
         return size;
   }
   return done;
}

static size_t waiting(mini_audio_t *a)
{
   state_t state = {0};
   if (a->pcm)
   {
      long room = a->pcm_free(a->pcm);
      return room < 0 || (size_t)room * 4 > a->size ? 0 : a->size - room * 4;
   }
   return a->query(0, 0, &state) ? 0 : state.busy;
}

static void *mini_audio_init(const char *device, unsigned rate, unsigned latency,
      unsigned block_frames, unsigned *new_rate)
{
   attributes_t how;
   FILE *file;
   int db          = -13;
   mini_audio_t *a = (mini_audio_t*)calloc(1, sizeof(*a));
   if (!a)
      return NULL;
   if (rate != 48000)
      *new_rate = rate = 48000;
   a->bytes_a_second = rate * 4;
   a->size           = ((size_t)a->bytes_a_second * (latency ? latency : 64) / 1000) & ~(size_t)15;

   if (access("/config/lib/libmi_ao.so", F_OK) && open_alsa(a, rate, latency ? latency : 64))
   {
      RARCH_LOG("[Mini] Sound through ALSA at %u Hz, %u bytes ahead.\n", rate, (unsigned)a->size);
      return a;
   }

   memset(&how, 0, sizeof(how));
   how.rate       = rate;
   how.sound_mode = STEREO;
   how.channels   = 2;
   how.samples    = MOST / 4;
   if (     !find_all(a)
         || a->set_attributes(0, &how)
         || a->enable(0))
      goto fail;
   if (a->enable_channel(0, 0))
   {
      a->disable(0);
      goto fail;
   }
   if ((file = fopen(VOLUME, "r")))
   {
      if (fscanf(file, "%d", &db) != 1)
         db = -13;
      fclose(file);
   }
   a->set_volume(0, db);
   a->set_mute(0, db <= -60);
   RARCH_LOG("[Mini] Sound at %u Hz, %u bytes ahead.\n", rate, (unsigned)a->size);
   return a;

fail:
   RARCH_ERR("[Mini] Can't open the sound output.\n");
   free(a);
   return NULL;
}

static ssize_t mini_audio_write(void *data, const void *buf, size_t size)
{
   mini_audio_t *a = (mini_audio_t*)data;
   size_t done     = 0;
   if (a->paused)
      return 0;
   if (a->pcm)
      return write_alsa(a, (const uint8_t*)buf, size);
   while (done < size)
   {
      frame_t frame;
      size_t ahead = waiting(a);
      size_t some  = size - done;
      if (ahead >= a->size)
      {
         if (a->nonblock)
            break;
         /* Until there is room for a little. The kernel's clock is coarse. */
         usleep(1000);
         continue;
      }
      if (some > a->size - ahead)
         some = (a->size - ahead) & ~(size_t)3;
      if (some > MOST)
         some = MOST;
      if (!some)
         break;
      memset(&frame, 0, sizeof(frame));
      frame.sound_mode = STEREO;
      frame.data[0]    = (uint8_t*)buf + done;
      frame.length     = some;
      if (a->send(0, 0, &frame, 0))
      {
         if (a->nonblock)
            break;
         usleep(1000);
         /* Dropping a little beats hanging if the output has gone wrong. */
      }
      done += some;
   }
   return done;
}

static bool mini_audio_stop(void *data)
{
   mini_audio_t *a = (mini_audio_t*)data;
   a->paused       = true;
   if (a->pcm)
      a->pcm_drop(a->pcm);
   else
      a->clear(0, 0);
   return true;
}

static bool mini_audio_start(void *data, bool is_shutdown)
{
   mini_audio_t *a = (mini_audio_t*)data;
   if (a->pcm && a->paused)
      a->pcm_prepare(a->pcm);
   a->paused = false;
   return true;
}

static bool mini_audio_alive(void *data) { return !((mini_audio_t*)data)->paused; }
static void mini_audio_set_nonblock_state(void *data, bool on) { ((mini_audio_t*)data)->nonblock = on; }
static bool mini_audio_use_float(void *data) { return false; }

static void mini_audio_free(void *data)
{
   mini_audio_t *a = (mini_audio_t*)data;
   if (a->pcm)
      a->pcm_close(a->pcm);
   else
   {
      a->clear(0, 0);
      a->disable_channel(0, 0);
      a->disable(0);
   }
   free(a);
}

static size_t mini_audio_write_avail(void *data)
{
   mini_audio_t *a = (mini_audio_t*)data;
   size_t ahead    = waiting(a);
   return ahead < a->size ? a->size - ahead : 0;
}

static size_t mini_audio_buffer_size(void *data) { return ((mini_audio_t*)data)->size; }

audio_driver_t audio_oss = {
   .init               = mini_audio_init,
   .write              = mini_audio_write,
   .stop               = mini_audio_stop,
   .start              = mini_audio_start,
   .alive              = mini_audio_alive,
   .set_nonblock_state = mini_audio_set_nonblock_state,
   .free               = mini_audio_free,
   .use_float          = mini_audio_use_float,
   .ident              = "mini",
   .write_avail        = mini_audio_write_avail,
   .buffer_size        = mini_audio_buffer_size,
};
