# Single-line chat composer footer

macOS captures of the native GPUI chat composer footer rendered via
`Window::render_to_image()` in the synthetic `--sidebar-test` fixture. No
personal session or daemon data is included.

- [Timeline, light theme (800px)](timeline-light.png): agent picker, model,
  effort, mode, and `Auto-accepting` alongside `185.4k / 1M`, voice, and
  Stop on a single untruncated row.
- [Timeline, dark theme (800px)](timeline-dark.png): same footer in dark mode.
- [Remote file upload, light theme (800px)](upload-light.png): upload progress
  (`Copying to m4max`) rendered beneath the uploading chips above the draft,
  keeping the bottom buttons on one line.
- [Bubbles, light theme (800px)](bubbles-light.png): single-line settings row
  under the draft field with context usage anchored on the right.
- [Timeline, narrow window (650px / 489px pane)](timeline-narrow-light.png):
  controls stay on one horizontally scrollable line with context usage, voice,
  and Stop anchored on the right.
