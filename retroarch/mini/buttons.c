/* RetroArch's buttons on the Miyoo Mini family, which the kernel presents as a
 * keyboard. Built in place of input/drivers_joypad/parport_joypad.c.
 *
 * The buttons get the numbers they have on the Flip, so that both share the
 * settings in card/Yinz/retroarch.cfg.
 *
 * Copyright (C) 2026 Yinzer Tech. GPL version 3 or later, like RetroArch. */

#include <fcntl.h>
#include <linux/input.h>
#include <stdint.h>
#include <string.h>
#include <unistd.h>

#include "../../config.def.h"
#include "../input_driver.h"
#include "../../verbosity.h"

static int buttons_fd = -1;
static uint32_t down;

static const uint16_t keys[] = {
   KEY_LEFTCTRL,  /*  0 B */
   KEY_SPACE,     /*  1 A */
   KEY_LEFTALT,   /*  2 Y */
   KEY_LEFTSHIFT, /*  3 X */
   KEY_RIGHTCTRL, /*  4 Select */
   0,             /*  5 Menu, which Yinz handles */
   KEY_ENTER,     /*  6 Start */
   0, 0,          /*  7 and 8 are sticks being pressed */
   KEY_E,         /*  9 L */
   KEY_T,         /* 10 R */
   KEY_UP, KEY_DOWN, KEY_LEFT, KEY_RIGHT, /* 11 to 14 */
   KEY_TAB,       /* 15 L2 */
   KEY_BACKSPACE, /* 16 R2 */
};
#define KEYS (sizeof(keys) / sizeof(keys[0]))

static void mini_joypad_destroy(void)
{
   if (buttons_fd >= 0)
      close(buttons_fd);
   buttons_fd = -1;
   down       = 0;
}

static void *mini_joypad_init(void *data)
{
   mini_joypad_destroy();
   buttons_fd = open("/dev/input/event0", O_RDONLY | O_NONBLOCK | O_CLOEXEC);
   if (buttons_fd < 0)
   {
      RARCH_ERR("[Mini] No buttons.\n");
      return NULL;
   }
   return (void*)-1;
}

static void mini_joypad_poll(void)
{
   struct input_event event;
   size_t i;
   while (buttons_fd >= 0 && read(buttons_fd, &event, sizeof(event)) == sizeof(event))
   {
      if (event.type != EV_KEY)
         continue;
      for (i = 0; i < KEYS; i++)
         if (keys[i] && keys[i] == event.code)
            down = event.value ? down | 1u << i : down & ~(1u << i);
   }
}

static bool mini_joypad_query_pad(unsigned pad) { return pad == 0 && buttons_fd >= 0; }
static const char *mini_joypad_name(unsigned pad) { return pad == 0 ? "Miyoo Mini" : NULL; }
static int16_t mini_joypad_axis(unsigned port, uint32_t axis) { return 0; }

static int32_t mini_joypad_button(unsigned port, uint16_t key)
{
   return port == 0 && key < KEYS && (down & 1u << key);
}

static int16_t mini_joypad_state(rarch_joypad_info_t *info, const struct retro_keybind *binds, unsigned port)
{
   int16_t pressed = 0;
   unsigned i;
   for (i = 0; i < RARCH_FIRST_CUSTOM_BIND; i++)
   {
      const uint64_t key = binds[i].joykey != NO_BTN ? binds[i].joykey : info->auto_binds[i].joykey;
      if ((uint16_t)key != NO_BTN && mini_joypad_button(info->joy_idx, (uint16_t)key))
         pressed |= 1 << i;
   }
   return pressed;
}

static void mini_joypad_get_buttons(unsigned port, input_bits_t *state)
{
   BIT256_CLEAR_ALL_PTR(state);
   if (port == 0)
      BITS_COPY32_PTR(state, down);
}

input_device_driver_t parport_joypad = {
   .init        = mini_joypad_init,
   .query_pad   = mini_joypad_query_pad,
   .destroy     = mini_joypad_destroy,
   .button      = mini_joypad_button,
   .state       = mini_joypad_state,
   .get_buttons = mini_joypad_get_buttons,
   .axis        = mini_joypad_axis,
   .poll        = mini_joypad_poll,
   .name        = mini_joypad_name,
   .ident       = "mini",
};
