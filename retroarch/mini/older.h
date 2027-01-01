/* Put in front of every source file of the 32-bit build, so that it also runs
 * with a C library older than the one it is built with: the A30's. These are
 * the only functions we use that have a newer version.
 * Copyright (C) 2026 Yinzer Tech. GPL version 3 or later, like RetroArch. */
#ifndef __ASSEMBLER__
__asm__(".symver powf,powf@GLIBC_2.4");
__asm__(".symver exp2f,exp2f@GLIBC_2.4");
__asm__(".symver fcntl64,fcntl@GLIBC_2.4");
#endif
