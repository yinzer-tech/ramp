/* RetroArch's buttons on the Miyoo Mini family and the A30, which the kernel presents as a
 * keyboard. Built in place of input/drivers_joypad/parport_joypad.c.
 *
 * The buttons get the numbers they have on the Flip, so that both share the
 * settings in card/Yinz/retroarch.cfg.
 *
 * The A30 also has a stick, which sends its place over a serial port: 0xFF, two
 * bytes of no use, x, y and 0xFE. Yinz says which port in YINZ_STICK.
 *
 * Copyright (C) 2026 Yinzer Tech. GPL version 3 or later, like RetroArch. */

#include <fcntl.h>
#include <linux/input.h>
#include <stdint.h>
#include <stdlib.h>
#include <string.h>
#include <sys/ioctl.h>
#include <termios.h>
#include <unistd.h>

#include "../../config.def.h"
#include "../input_driver.h"
#include "../../verbosity.h"

static int buttons_fd = -1;
/* What is pressed, and what of it the game gets to see. */
static uint32_t held, down;
static bool menu;
#define DIRECTIONS (15u << 11)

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

static int stick_fd = -1;
static uint8_t message[6];
static unsigned received;
/* Left and right, then up and down. The middle is where it first rests, and the
 * reach grows when it turns out to go further. */
static struct { int middle, reach, value; } axes[2];

static void stick_open(const char *port)
{
   struct termios how;
   if (!port || (stick_fd = open(port, O_RDONLY | O_NOCTTY | O_NONBLOCK | O_CLOEXEC)) < 0)
      return;
   if (!tcgetattr(stick_fd, &how))
   {
      cfmakeraw(&how);
      cfsetspeed(&how, B9600);
      how.c_cflag |= CLOCAL | CREAD;
      tcsetattr(stick_fd, TCSANOW, &how);
   }
   memset(axes, 0, sizeof(axes));
   received = 0;
}

static void stick_moved(unsigned n, int raw)
{
   int from;
   if (!axes[n].reach)
   {
      axes[n].middle = raw >= 96 && raw <= 160 ? raw : 128;
      axes[n].reach  = 50;
   }
   from = raw - axes[n].middle;
   if (abs(from) > axes[n].reach)
      axes[n].reach = abs(from);
   axes[n].value = abs(from) < 8 ? 0 : from * 32767 / axes[n].reach;
}

static void stick_poll(void)
{
   uint8_t byte;
   while (stick_fd >= 0 && read(stick_fd, &byte, 1) == 1)
   {
      if (!received && byte != 0xFF)
         continue;
      message[received++] = byte;
      if (received < sizeof(message))
         continue;
      received = 0;
      if (byte != 0xFE)
         continue;
      stick_moved(0, message[3]);
      stick_moved(1, message[4]);
   }
}

/* The Minis have one device. The A30 has several: take the one with an A. */
static int buttons_open(void)
{
   char path[] = "/dev/input/event0";
   for (; path[sizeof(path) - 2] <= '9'; path[sizeof(path) - 2]++)
   {
      uint8_t has[KEY_MAX / 8 + 1] = {0};
      int fd = open(path, O_RDONLY | O_NONBLOCK | O_CLOEXEC);
      if (fd < 0)
         continue;
      if (ioctl(fd, EVIOCGBIT(EV_KEY, sizeof(has)), has) >= 0 && has[KEY_SPACE / 8] & 1 << KEY_SPACE % 8)
         return fd;
      close(fd);
   }
   return open("/dev/input/event0", O_RDONLY | O_NONBLOCK | O_CLOEXEC);
}

static void mini_joypad_destroy(void)
{
   if (stick_fd >= 0)
      close(stick_fd);
   stick_fd   = -1;
   if (buttons_fd >= 0)
      close(buttons_fd);
   buttons_fd = -1;
   held       = down = 0;
   menu       = false;
}

static void *mini_joypad_init(void *data)
{
   mini_joypad_destroy();
   buttons_fd = buttons_open();
   if (buttons_fd < 0)
   {
      RARCH_ERR("[Mini] No buttons.\n");
      return NULL;
   }
   stick_open(getenv("YINZ_STICK"));
   return (void*)-1;
}

static void mini_joypad_poll(void)
{
   struct input_event event;
   size_t i;
   stick_poll();
   while (buttons_fd >= 0 && read(buttons_fd, &event, sizeof(event)) == sizeof(event))
   {
      if (event.type != EV_KEY)
         continue;
      if (event.code == KEY_ESC)
         menu = event.value;
      for (i = 0; i < KEYS; i++)
         if (keys[i] && keys[i] == event.code)
            held = event.value ? held | 1u << i : held & ~(1u << i);
   }
   /* On a Mini, Menu with a direction is for Yinz: volume and brightness. */
   down = menu ? held & ~DIRECTIONS : held;
}

static bool mini_joypad_query_pad(unsigned pad) { return pad == 0 && buttons_fd >= 0; }
static const char *mini_joypad_name(unsigned pad) { return pad == 0 ? "Miyoo" : NULL; }

static int16_t mini_joypad_axis(unsigned port, uint32_t axis)
{
   if (port)
      return 0;
   if (AXIS_NEG_GET(axis) < 2)
      return axes[AXIS_NEG_GET(axis)].value < 0 ? axes[AXIS_NEG_GET(axis)].value : 0;
   if (AXIS_POS_GET(axis) < 2)
      return axes[AXIS_POS_GET(axis)].value > 0 ? axes[AXIS_POS_GET(axis)].value : 0;
   return 0;
}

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
