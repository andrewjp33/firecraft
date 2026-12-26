// See stdlib.h. There is nowhere to print to: libwebp only does with its debug settings.
#pragma once
#include <stddef.h>
#define fprintf(...) ((void)0)
#define printf(...) ((void)0)
#define snprintf(...) (0)
