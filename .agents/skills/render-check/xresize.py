#!/usr/bin/env python3
"""Resizes the X window with the given id: xresize.py ID WIDTH HEIGHT."""
import ctypes, sys
x = ctypes.CDLL("libX11.so.6")
x.XOpenDisplay.restype = ctypes.c_void_p
d = x.XOpenDisplay(None)
if not d:
    sys.exit("xresize: cannot open the display")
x.XResizeWindow(ctypes.c_void_p(d), ctypes.c_ulong(int(sys.argv[1], 0)),
                ctypes.c_uint(int(sys.argv[2])), ctypes.c_uint(int(sys.argv[3])))
x.XFlush(ctypes.c_void_p(d))
