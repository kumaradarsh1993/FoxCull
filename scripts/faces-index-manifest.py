"""Give the built faces_index.exe the manifest Windows needs to start it.

The program links all of FoxCull, and with it functions of Common Controls 6 that
Windows only hands to a program with a manifest that asks for them. Tauri's build
gives one to the app and none to examples.

    cargo build --release --example faces_index
    python scripts/faces-index-manifest.py <target>/release/examples/faces_index.exe
"""
import ctypes
import sys
from ctypes import wintypes

MANIFEST = b"""<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<assembly xmlns="urn:schemas-microsoft-com:asm.v1" manifestVersion="1.0">
  <dependency><dependentAssembly>
    <assemblyIdentity type="win32" name="Microsoft.Windows.Common-Controls" version="6.0.0.0"
      processorArchitecture="*" publicKeyToken="6595b64144ccf1df" language="*"/>
  </dependentAssembly></dependency>
</assembly>"""
RT_MANIFEST = 24

k = ctypes.WinDLL("kernel32", use_last_error=True)
k.BeginUpdateResourceW.restype = wintypes.HANDLE
k.BeginUpdateResourceW.argtypes = [wintypes.LPCWSTR, wintypes.BOOL]
k.UpdateResourceW.argtypes = [wintypes.HANDLE, ctypes.c_void_p, ctypes.c_void_p, wintypes.WORD, ctypes.c_void_p, wintypes.DWORD]
k.EndUpdateResourceW.argtypes = [wintypes.HANDLE, wintypes.BOOL]

h = k.BeginUpdateResourceW(sys.argv[1], False)
ok = h and k.UpdateResourceW(h, RT_MANIFEST, 1, 1033, MANIFEST, len(MANIFEST)) and k.EndUpdateResourceW(h, False)
sys.exit(None if ok else f"Windows error {ctypes.get_last_error()}")
