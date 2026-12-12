#!/usr/bin/env bash
# Gathers the GStreamer plugins the AppImage carries (tauri.conf.json's `bundleMediaFramework`) into one folder and
# points Tauri's linuxdeploy GStreamer plugin at it (GSTREAMER_PLUGINS_DIR in $GITHUB_ENV, or printed when run by hand).
#
# Why: the AppImage carries GStreamer's core libraries (WebKitGTK links them), and without its own plugins it loads
# the user's distro's, built for another GStreamer version; the web view's page process crashed on the first voice
# message (2026-11-10). gst-libav decodes AAC (Instagram's and WhatsApp's voice messages), H.264 (most videos) and
# H.265; aom (gst-plugins-bad, with the libaom WebKitGTK already brings) decodes AV1, which gst-libav doesn't.
#
# On GitHub's runner the packages are installed with apt. On a local Linux machine without sudo, gst-libav and
# gst-plugins-bad can be unpacked into a local sysroot (~/.local/sysroot).
set -euo pipefail

# What WebKitGTK plays and records with: playback and parsing, audio out and in (PulseAudio, which PipeWire also
# serves), WebAudio, MediaRecorder (encodebin), the containers and codecs chat media comes in, and GL video upload.
plugins=(
  coreelements typefindfunctions playback app pbtypes rawparse gio
  audioconvert audioresample volume autodetect pulseaudio audiomixer interleave audiotestsrc
  opengl videoconvertscale videofilter videorate videotestsrc
  isomp4 matroska ogg wavparse audioparsers id3demux encoding
  libav opus vorbis flac mpg123 vpx theora aom
)

arch_dir=/usr/lib/x86_64-linux-gnu
sources=("$arch_dir/gstreamer-1.0")

if [ "${RUNNER_ENVIRONMENT:-}" = "github-hosted" ]; then
  sudo apt-get install -y gstreamer1.0-plugins-base gstreamer1.0-plugins-good gstreamer1.0-libav gstreamer1.0-gl \
    gstreamer1.0-pulseaudio gstreamer1.0-plugins-bad
else
  sysroot="$HOME/.local/sysroot"
  if [ ! -e "$sysroot/root$arch_dir/gstreamer-1.0/libgstlibav.so" ]; then
    (cd "$sysroot/debs" && apt-get download gstreamer1.0-libav)
    dpkg -x "$(ls -t "$sysroot"/debs/gstreamer1.0-libav_*.deb | head -1)" "$sysroot/root"
    echo "Unpacked gst-libav into the sysroot (system GStreamer $(dpkg-query -W -f '${Version}' libgstreamer1.0-0))"
  fi
  if [ ! -e "$sysroot/root$arch_dir/gstreamer-1.0/libgstaom.so" ]; then
    (cd "$sysroot/debs" && apt-get download gstreamer1.0-plugins-bad)
    dpkg -x "$(ls -t "$sysroot"/debs/gstreamer1.0-plugins-bad_*.deb | head -1)" "$sysroot/root"
    echo "Unpacked gst-plugins-bad into the sysroot (for aom)"
  fi
  sources+=("$sysroot/root$arch_dir/gstreamer-1.0")
  # linuxdeploy's GStreamer plugin runs patchelf from PATH (env.sh puts the sysroot's bin first).
  if [ ! -x "$sysroot/root/usr/bin/patchelf" ]; then
    (cd "$sysroot/debs" && apt-get download patchelf)
    dpkg -x "$(ls -t "$sysroot"/debs/patchelf_*.deb | head -1)" "$sysroot/root"
  fi
fi

dir="${RUNNER_TEMP:-/tmp}/omnia-gstreamer-plugins"
rm -rf "$dir"
mkdir -p "$dir"
for p in "${plugins[@]}"; do
  found=
  for s in "${sources[@]}"; do
    if [ -e "$s/libgst$p.so" ]; then
      ln -s "$s/libgst$p.so" "$dir/"
      found=1
      break
    fi
  done
  [ -n "$found" ] || { echo "GStreamer plugin $p not found in ${sources[*]}" >&2; exit 1; }
done
echo "Gathered ${#plugins[@]} GStreamer plugins in $dir"

if [ -n "${GITHUB_ENV:-}" ]; then
  echo "GSTREAMER_PLUGINS_DIR=$dir" >> "$GITHUB_ENV"
else
  echo "GSTREAMER_PLUGINS_DIR=$dir"
fi
