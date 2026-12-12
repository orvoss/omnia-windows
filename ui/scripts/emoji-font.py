# Re-cuts the bundled emoji font slices (src/theme/fonts/noto-color-emoji-*.woff2) from Google's COLRv1 build of
# Noto Color Emoji, each slice keeping exactly the codepoints it has now, so src/theme/emoji-font.css stays valid.
#
# It must be the COLRv1 build: WebView2 (Chromium) can't draw OpenType-SVG colour fonts, which is what fontsource
# ships, and shows nothing for every emoji.
#
#   python3 -m venv /tmp/ft && /tmp/ft/bin/pip install fonttools brotli
#   curl -LO https://raw.githubusercontent.com/googlefonts/noto-emoji/<tag>/2D/fonts/Noto-COLRv1.ttf
#   /tmp/ft/bin/python -I scripts/emoji-font.py Noto-COLRv1.ttf src/theme/fonts
#
# Also copy that tag's 2D/fonts/LICENSE to src/theme/fonts/NotoColorEmoji-OFL.txt.
import glob
import os
import sys

from fontTools import subset
from fontTools.ttLib import TTFont

source, fonts = sys.argv[1:3]
for path in sorted(glob.glob(os.path.join(fonts, "noto-color-emoji-*.woff2"))):
    codepoints = sorted(TTFont(path).getBestCmap())
    options = subset.Options()
    options.flavor = "woff2"
    options.layout_features = ["*"]  # the ligatures that make skin tones, ZWJ sequences and flags
    options.name_IDs = ["*"]
    options.notdef_outline = True
    font = subset.load_font(source, options)
    subsetter = subset.Subsetter(options)
    subsetter.populate(unicodes=codepoints)
    subsetter.subset(font)
    subset.save_font(font, path, options)
    print(os.path.basename(path), len(codepoints), "codepoints", os.path.getsize(path), "bytes")
