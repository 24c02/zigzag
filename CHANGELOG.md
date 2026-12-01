# Changelog

## Unreleased

- Import a reference image beneath stitches as a dimmed backdrop. Select, move and
  scale it with the normal tools, undo edits, and hide or lock it in Layers.
  Embedded SVG images render too. Images stay in local SVG files and are
  left out of shares and cloud uploads. Local recovery keeps images and save
  paths, writing each source once. Cloud downloads keep local images in place,
  and conflict copies retain them. Reference edits do not replan stitches.

## 0.1.15 — 2026-11-29

- A Sequence panel beside Layers lists the design as it sews: a bar for
  each color block, in the machine's order, with its objects under it.
  Drag a row or a whole block to sew it somewhere else. It opens in front
  of Layers in a new layout. Thanks to wesleydanieell for the idea and
  the feedback on it
  ([#49](https://github.com/simpsoka/zigzag/issues/49)).
- Each row says what the thread does after its object, and lets you say
  it: Trim, Jump (carried to the next object uncut, to snip by hand), Run
  (sewn on to the next) or Stop, as the connectors of Wilcom and Hatch.
  What you set shows in blue; what ZigZag decides (a cut, a connection, a
  thread change) shows in gray for the row you point at or select, or for
  every row with the panel menu's Always Show Trims. Pointing at one
  shows it on the canvas: a red point for a cut, the yellow line for a
  connection. The same settings are in the Stitch panel, under Trim and
  Connect, and Layers rows have them too.
- A text's row opens to its letters, in the order sewn, each with the
  same place for the thread after it: cut between two letters, or run or
  jump from one to the next, and the text stays editable.
- Fills can fade: the rows open up across the shape until what's sewn
  under it shows through, for soft shading in thread. The agent shades
  with faded fills when asked.
- The stitch-out bar shows the design's stops in their thread colors;
  hover one for its thread or a break for the change there, and step from
  stop to stop with the arrows, View › Previous Stop / Next Stop, or `,`
  and `.`. It opens up while it plays. Thanks to MarcoDjallo for the idea
  ([#51](https://github.com/simpsoka/zigzag/issues/51)).
- Updates download in the background and wait for Relaunch to Update.
  The new copy is checked before it replaces the old one, which is kept
  so you can go back; Help › What's New shows what changed.
- Opens and places Coloreel CSE files, in the colors their threads are
  given. A gradient or stripes along a thread, which only a Coloreel unit
  can sew, comes in as one flat color.
- Direct Selection: Shift-click picks several objects, and a drag moves
  them together.
- Open from Cloud opens on what's kept on this computer, sorts, shows a
  list or pictures, and goes to the tab a design is already open in.
- Send to Machine names the machine that wasn't found and lets you change
  it from there; the Wi-Fi search says how many it found.
- Threads lists each thread once. Connect and Blend are in Object ›
  Simplify Design. A hidden color block keeps its place in the Sequence,
  its name struck through, and its thread leaves the Threads list.
- Faster where it was felt most (measured on a Mac, on a traced logo of
  16,000 stitches; the stitches themselves are unchanged):
  - Typing on the canvas: a keystroke takes about 10 ms where it took
    about 29, nearly 3× faster.
  - Changing a text's font: the switch is about 5× faster (1 to 2 ms
    from 8) and the frame after it about 6× (2 to 3 ms from 15 to 20).
  - The first shape drawn in a design with no text no longer waits for
    every font on the computer to be read: under 10 ms, where it could
    stall for a second.
- Typing a space into text on the canvas no longer starts the stitch-out
  playing, and text of only spaces no longer makes the object vanish.
  Thanks to Ansuman Samal for the fix
  ([#53](https://github.com/simpsoka/zigzag/pull/53)) and Ron Nabuurs for
  the report ([#52](https://github.com/simpsoka/zigzag/issues/52)).
- Machine files: a JEF file cuts the thread before a short move where it
  used to carry it across, and a PES or PEC file no longer marks every
  move as a trim.
- Agents: a batch takes up to 256 steps, and one step can change any
  number of objects; a cut, stop or connection an agent sets shows in
  gray, as ZigZag's own do, and leaves the sewing order as it was.
- Fixes: the trace window stays on screen and can be moved; the Issues
  list shows all of itself; recovery files are written off the window's
  thread, so saving them no longer holds up a frame; Clean Up leaves live
  lettering alone; VP3 files' trims are read as trims; and several rare
  crashes on malformed files and settings are gone.

[Full release notes](packaging/releases/0.1.15.md)
· [Downloads](https://github.com/simpsoka/zigzag/releases/tag/v0.1.15)

## 0.1.14 — 2026-11-28

- macOS: menu commands and keyboard shortcuts keep working after changing
  the interface language in Settings › General › Language.

[Full release notes](packaging/releases/0.1.14.md)
· [Downloads](https://github.com/simpsoka/zigzag/releases/tag/v0.1.14)

## 0.1.13 — 2026-11-28

- Send to Machine: Brother and Baby Lock machines with Wireless LAN
  (SE700, SE2000, PE900, Innov-is and others) take a design over your
  network, and ones plugged in by their USB cable take it as a drive.
  The window finds the machine, checks the design fits its field and
  memory, sends it in the machine's format and says where it is on the
  machine. Machines connected to before are remembered, and one can be
  added by its address in Settings › Machines. Not yet tried with a
  real machine.
- 59 more machines (Brother, Baby Lock, BERNINA, bernette, Janome, Elna,
  Husqvarna Viking, PFAFF, Singer, Melco, Tajima, Ricoma), chosen by
  brand. Settings › Machines lists your machines: add one with +, rename
  it by clicking its name, and tick one as the default ZigZag starts on.
- The machine is the app's, not each file's: choosing one sets every
  open design up for it, and a file is set up for it as it opens.
- Cloud designs: File › Save to Cloud keeps a design in your zigzag.diy
  account and File › Open from Cloud… opens it on any computer signed
  in. A design changed in both places asks which to keep, and the other
  is kept beside it.
- ZigZag in eleven more languages: German, French, Spanish, Italian,
  Brazilian Portuguese, Dutch, Polish, Turkish, Japanese, Simplified
  Chinese and Korean, in Settings › General › Language and the Windows
  installer. Lengths can be typed with a decimal comma.
- A Compact layout (Settings › General › Layout) with slimmer bars and
  narrower panels, and two-finger pan and pinch on touch screens.
- Stitch panel: the stitch types sit in one row with the rest behind
  "…", can be dragged into your own order, and the one in use, clicked
  again, turns stitching off.
- Thread charts: Madeira Polyneon joins Brother and Janome (425
  threads). Charts run as a rainbow or by number, each maker's whole
  chart is a palette, and a thread keeps the name of the chart it's
  from whichever chart is showing.
- Lettering in a font another computer hasn't got is set there in one
  like it (serif, sans, script or monospace), and Share says which
  fonts only this computer has.
- A saved design's canvas is the size of its hoop, so it opens whole in
  other apps.
- macOS: files opened from the Finder (double-click, Open With, the
  Dock) open as tabs.
- An EXP is exported with BERNINA's `.inf` thread colors beside it.
- Settings › General › Renderer chooses what draws the window (Metal,
  DirectX or Vulkan, or OpenGL); if one can't start, ZigZag starts
  again with the other.
- Help › Getting Started and Tools Glossary open the guides on
  zigzag.diy.
- File › Send to Skitch… is now Send to Machine…; agents have
  `send_to_machine` (with `host` or `drive`), and the command line has
  `zigzag wlan find | info | send` and `zigzag usb list | send`.

[Full release notes](packaging/releases/0.1.13.md)
· [Downloads](https://github.com/simpsoka/zigzag/releases/tag/v0.1.13)

## 0.1.12 — 2026-11-25

- A machine file placed with File › Place comes in as one group named
  after the file, with its whole name (words that are also stitch types
  too, like "Red Cross Logo"); renamed and copied groups keep theirs.
- Agents can place files with `place_file`, and the command line with
  `zigzag convert … --place FILE[@X,Y]` (PES, PEC, DST, EXP, JEF or VP3).
- The Pathfinder has all of Illustrator's operations: Divide, Trim,
  Merge, Crop, Outline and Minus Back join the Shape Modes, in the
  Transform panel and Object › Pathfinder, with Repeat Pathfinder (⌘4).
  Trim and Merge take out stitching hidden under what's sewn later;
  Outline makes running stitch along every edge, sewn once.
- A group selected among other objects is one shape to the Shape Modes,
  results stay in the group their objects were in, and corners stay
  sharp.
- Bundled lettering fonts work offline, including six single-line fonts
  for running stitch; more fonts can be downloaded from the font menu.
- Use artwork as a motif for patterned fills or repeated running stitch.
- Print Worksheet includes a picture of each color stop, thread-chart
  matches, adjustable production times and an optional client proof page.
- Open Recent and Contact Support are available from the menus.
- Trim Before can be set per object; manual routes survive saving and
  reopening, and travel previews stay clear while transforming objects.
- Windows downloads include an installer and Azure-signed executables.

[Full release notes](packaging/releases/0.1.12.md)
· [Downloads](https://github.com/simpsoka/zigzag/releases/tag/v0.1.12)

## 0.1.11 — 2026-11-23

- Layers shows a picture of each layer beside its stitch type, in rows
  laid out as Illustrator's.
- Layers are dragged into groups and out of them, and one group into
  another; Object › Group and Ungroup (⌘G, ⇧⌘G).
- A group with other layers sewn between its own is a row for each run,
  each selected, hidden, locked and opened on its own.
- Added artwork no longer arrives as one group of everything in it.
- A docked panel's bottom edge sets its height, and the Stitch panel
  keeps one height whichever layer is selected.
- VP3 files open, and File › Place takes machine files.
- Agents group what they draw, and can group and ungroup objects.
- On Windows, ZigZag opens without a console window.

[Full release notes](packaging/releases/0.1.11.md)
· [Downloads](https://github.com/simpsoka/zigzag/releases/tag/v0.1.11)

## Previous releases

- [0.1.10](packaging/releases/0.1.10.md): a Setup page in the Agent panel
  to install an assistant and sign in, Antigravity as a third agent, Jump
  Stitches and Smart Guides remembered, the file checker's engine.
- [0.1.9](packaging/releases/0.1.9.md): the agent reviews a design as an
  embroiderer would, chosen trim settings are kept, pull-compensated
  fills, Auto-Hide for the Agent panel, tabs that show their stitches at
  once.
- [0.1.8](packaging/releases/0.1.8.md): sharing to zigzag.diy, opening
  shared designs, an account that syncs machines and palettes, variable
  fonts, queued messages to the agent.

- [0.1.7](packaging/releases/0.1.7.md): chats kept with each design, images
  and slash commands in the prompt, design review, Blend, files opened in
  the running window.
- [0.1.6](packaging/releases/0.1.6.md): satin lettering read stroke by
  stroke with Corners, Break into Columns, Annotate and versions for the
  agent, stitch checks in Issues.
- [0.1.5](packaging/releases/0.1.5.md): Rotate, Curvature, Blob Brush,
  Lasso, Shape Builder, Knife and Eyedropper tools, Layers with the top at
  the top, a movable task bar, interface size.
- [0.1.4](packaging/releases/0.1.4.md): live corner handles, Add Outline,
  Simplify Design, draggable layers, unsaved-changes prompt on quit.

- [0.1.3](packaging/releases/0.1.3.md): machine profiles, in-app updates,
  satin lettering from filled letters, locking and hiding, more hoops.
- [0.1.2](packaging/releases/0.1.2.md): travel routed through fills and
  under later stitching, a Connect slider, and Skitch sewing fixes.
- [0.1.1](packaging/releases/0.1.1.md): faster editing and stitch planning,
  copy/paste and export fixes, and Windows builds through GitHub Actions.
- [0.1.0](packaging/releases/0.1.0.md): initial release.
