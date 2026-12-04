## What's new in 0.4.0

- **Stickers:** give any image, text or sticker stamp a white die-cut border, a stroke, a shadow, a glow, an overlay
  or a bevel (Sticker tab; presets such as Classic sticker; Copy / Paste Style). Press **4** on a stamp to open the
  **Sticker view**: the sticker on the left, the model on the right, following every change. A sticker has layers -
  pictures, text and shapes - and you can paint, erase, fill, select, cut out a background (Remove Background, Magic
  Eraser, Color to Alpha, or Cut Out Box: drag a box around the object of a photo), crop, resize, mask and clip, with
  the mouse, a pen or the tablet companion. The sticker tray and a sticker library keep stickers for later.
- **Edit in PhotoCraft or Photoshop:** "Edit in <editor>" opens a sticker, or a texture paint layer, in your editor;
  press Ctrl+S there and the model updates by itself, in place. Layers come back one by one; text you did not change
  stays text. Help > Working with PhotoCraft and Photoshop explains the settings (in Photoshop: Maximize PSD and PSB
  File Compatibility = Always).
- **Drag and drop, copy and paste:** drop pictures from Explorer or a browser exactly where you want them on the
  model; drag stickers and layers out as PNG files; copy and paste pictures and text with other programs.
- **Live PNG copies and a watched folder:** keep a PNG of a sticker or a paint layer up to date for PhotoCraft's Place
  Linked; File > Watch Folder for Stickers... turns every PNG of a folder (PhotoCraft's Image Assets) into a tray
  sticker that updates itself.
- **Steady wrap:** wrapped stickers keep their angle while you drag them over low-poly or jagged models, and a new
  per-stamp option, Steady wrap (on for new wrapped stamps), lays a picture around a small raised part under its
  middle, such as an antenna on a dome, instead of over it. On a flat-faceted model a flat picture still looks a
  little different on each facet.
- **Unmirror:** a model whose mirrored halves or repeated parts share one texture area showed a design placed on one of
  them on all of them. New from Model now offers Unmirror for such models: each part gets its own texture set (a copy
  of the texture to start with), so a design shows only where you put it. Export can write the changed model too
  (Model: an .obj + .mtl pointing at the exported textures) for use in other programs.
- Projects with stickers need this version or newer to open; projects from 0.3.0 open and export exactly as before.
- Help > About > Licences... lists the licence of the PhotoCraft code the sticker editor adapts (also installed in
  the `licenses` folder).

## What's new in 0.3.0

- **Pen tablets and pen displays:** pen pressure now changes the brush size (and, if you choose, the flow) in 3D and
  2D, for painting and erasing. Turn the pen around to erase; the previous tool comes back when you turn it again.
  Hold the lower pen button and drag to orbit (3D) or pan (2D). Settings: Tool tab > Brush options > Pen pressure.
  Works with Windows Ink (the default in most tablet drivers); for older drivers, Help > Tablet setup > Tablet
  input: WinTab. Mouse painting is unchanged.
- **Tablet companion:** draw into the editor from an Android tablet (USB cable, Wi-Fi or Bluetooth). The tablet shows
  this window live and sends the pen with pressure, your fingers and the keyboard back. Help > Tablet companion...
  The tablet app "Tablet Companion" is downloaded separately from
  https://github.com/Maviman/tablet-companion/releases (it is not part of this installer). Off until you turn a link
  on; the picture and input are not encrypted (use Wi-Fi only on a network you trust).

## What's new in 0.2.0

- **Objects:** a model with several objects (e.g. a chess set) now keeps them apart. The new **Objects** tab lists
  them; click one there, or in the 3D view with the Navigate tool, to select it. **Object** menu: Hide (H),
  Isolate (Shift+H), Show all (Alt+H), Frame selection (Shift+F). Hidden objects are not drawn and do not block
  painting, fills, stamps or wraps. Projects remember which objects are hidden.
- **Tabs:** the side panel is now two tab groups, like Photoshop: **Tool | Color | Texture sets | Objects** above and
  **Layers | Brush | Text** below. Drag the line between them to resize; double-click it to go back to automatic.
  Click the colour chip in the toolbar to jump to the Color tab.

## Install

1. Download **WrappedTextureEditor-@VERSION@-Setup.exe** below.
2. Run it. No admin rights are needed: it installs for your Windows user only, into
   `%LOCALAPPDATA%\Programs\Wrapped Texture Editor`, and adds Start Menu shortcuts (a desktop shortcut is optional).
3. The setup checks your graphics driver and tells you if Vulkan or DirectX 12 is missing.

**Windows SmartScreen:** the installer is not code-signed, so Windows may show "Windows protected your PC".
Click **More info**, then **Run anyway**. If your browser marks the download as unsafe, choose **Keep**. You can check
the file against `SHA256SUMS.txt` first (PowerShell: `Get-FileHash .\WrappedTextureEditor-@VERSION@-Setup.exe`).

**Upgrading:** run a newer Setup.exe. It replaces the installed version in place and keeps your settings and choices.

**Uninstalling:** Settings > Apps > Installed apps > Wrapped Texture Editor > Uninstall. Your settings are kept unless
you choose to delete them; your projects and exported textures are never touched.

Requirements: 64-bit Windows 10 (1809) or 11 and a graphics driver with Vulkan or DirectX 12 (any NVIDIA, AMD or Intel
GPU from the last ~10 years with a current driver). Nothing else: no Visual C++ runtime, Python or other download.
