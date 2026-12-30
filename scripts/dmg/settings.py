# How the macOS disk image looks when opened: dmgbuild's settings, used by
# scripts/package-release.sh, which defines `stage` (a folder holding what goes in the image) and
# `here` (this folder). The background's arrow and text are drawn to fit (background.py).
import os.path

app = "FireCraft.app"
notices = "Read Me and Licenses"

files = [os.path.join(defines["stage"], name) for name in (app, notices)]
symlinks = {"Applications": "/Applications"}

format = "UDZO"  # opens on every macOS FireCraft runs on
compression_level = 9

# dmgbuild adds background@2x.png to it, for Retina screens.
background = os.path.join(defines["here"], "background.png")
window_rect = ((200, 120), (640, 510))
default_view = "icon-view"
icon_size = 100
text_size = 13
# Each icon's middle.
icon_locations = {
    app: (160, 195),
    "Applications": (480, 195),
    notices: (320, 365),
}
