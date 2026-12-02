# Changelog

## 0.1.16 — 2026-12-01

- A Shapes view, beside Thread and Stitch Lines in the status bar (and
  View › Shapes), for designing: each object is a flat shape in its
  thread color, on your fabric. An edit shows at once, however long its
  stitches take, and they're updated once you pause; an export, the
  Skitch window or an agent doesn't wait for the pause. It doesn't show
  what only stitches do, so check Thread before you sew. Thread is still
  what ZigZag opens in.
- File › Import Reference Image… puts a picture under the stitches to
  trace over: in the middle of the hoop, locked and dimmed, and never
  sewn. Its row in Layers sets its opacity, hides it or unlocks it, and
  pictures embedded in an SVG are shown the same way. Images stay in
  your file, and are left out of shares and cloud uploads. Thanks to
  wesleydanieell ([#60](https://github.com/simpsoka/zigzag/pull/60)).
- The Type on a Path tool, with Type in the tool strip: click a path, or
  a shape's edge, and type. Brackets at the text's start and end set
  where on the path it begins and ends, and the one in the middle slides
  it along or flips it. The Type tool puts text along an open line you
  click. Deleting the text deletes its path too. It replaces Arc Over
  and Arc Under; text on an arc stays as it is.
- Kern, in the Lettering panel, goes by the cursor: click between two
  letters to set the space between them, or select several. The panel no
  longer has Scale or Case: stretched text has its Width there, with
  Reset, and Type › Change Case sets its case.
- With several objects selected, a change in the Stitch panel applies to
  all of them with the same stitch type, and so does the Angle tool. A
  setting they don't share shows a question mark, and whatever you set
  it to is for all of them. With different stitch types selected, a
  Multiple tile takes the place of settings they don't share. Thanks to
  rem-code-s for the report
  ([#56](https://github.com/simpsoka/zigzag/issues/56)).
- Click an object's stitch type in Layers or Sequence to pick another
  from a small bar.
- Panels fit themselves to their dock as you make it narrower: each
  setting stays on one line, lengths leave off their unit, and narrower
  still, numbers and menus are underlined text to click. In the Compact
  layout, or a narrow panel, a row of Layers or Sequence keeps its eye,
  lock and stitch type in a menu, so its name has the room. More, at the
  bottom of the Stitch and Document panels, opens the settings they
  leave out, and stays as you leave it.
- Preview a design on fabric: click the swatch next to Preview on's
  color in the Document panel for a library of 17 fabrics, tinted with
  that color. It's saved with the design and never changes the stitches.
- Four more fabrics to sew on: Light woven, Performance knit, Towel and
  high pile, and Leather and vinyl, each with its own density, stitch
  length, pull compensation and underlay.
- A fill's underlay can be picked, as a satin's can: an edge walk, rows,
  both or neither. Automatic is what the fabric needs, as before.
- A shape set to Satin that's too wide to be one (over 8 mm) is still
  filled, but now says so, in the Stitch panel, on its row in Layers and
  in Issues. A narrow fill is said to look cleaner as satin only where
  it would.
- A connection clicked on the canvas stays in hand while you use the
  panels, and both the objects it goes between are marked in Layers and
  Sequence. Turning off Run to Next takes a route drawn on the canvas
  with it. After the last object in a thread there's no longer a cut or
  a stop to set.
- The Agent panel's agent no longer goes round and round on a problem it
  can't fix: one that outlasts its fixes it's told to leave, and to say
  so. Its turn has a time limit (asked to finish at 5 minutes, to wrap
  up at 10, stopped 5 minutes later), with Keep Going for 10 minutes
  more. Its changes are kept.
- AI features can be turned off, in Settings › General or the Agent
  panel's menu: the panel, its commands, comments on the canvas, Fix and
  the server agents connect to all go, and come back as they were.
- Faster: opening a big design, or one with lettering, shows the artwork
  at once and the stitches when they're ready; a design of many traced
  shapes set to Satin that took over a minute to plan takes a few
  seconds, with the same stitches; and zoomed in, jump lines and
  outlines are only drawn where they show.
- Saving a design replaces the file only once the new one is whole on
  disk: a crash, a full disk or a drive pulled part-way left the design
  cut short. Settings, machines, palettes and the panel layout are
  written the same way. Unsaved changes made just before Simplify, Round
  Corners or Rotate was opened are kept through a quit.
- Updates are only installed if they're signed with a Developer ID that
  Apple issued to ZigZag's developer, and a download that stops arriving
  is given up and tried again later.
- Connecting to the Skitch always comes to an end: after about 40
  seconds without an answer its window says why, with Try Again, and one
  that stops answering is taken as lost after 10 seconds. The status bar
  says less of a Skitch that's at rest.
- A satin shape or letter is cut into the same columns every time: they
  could depend on what had been planned before it, so a design could sew
  a little differently in the studio than from a freshly opened file.
  Some are now cut a little differently than in 0.1.15, and sew as
  cleanly as before.
- An SVG that begins with a `<!DOCTYPE>` line opens, as Illustrator's
  Save As SVG and older Inkscape write.
- Fixes: Offset Path and Outline Stroke on several objects keep each
  one's thread and settings; Delete from a layer's right-click menu no
  longer closes ZigZag; the Transform panel's Rotate turns the selection
  once; selecting an object no longer resizes or moves it; a palette's
  new name is kept; Undo still goes back one step after Smooth, Path
  Eraser, Join or Clean Up can't change a path; a design exported from a
  share link ties off before a jump left uncut; a text's rows no longer
  answer for each other when Layers and Sequence both show (thanks to
  wesleydanieell, [#59](https://github.com/simpsoka/zigzag/pull/59));
  and design files with absurd sizes in their settings can't hang ZigZag.

[Full release notes](packaging/releases/0.1.16.md)
· [Downloads](https://github.com/simpsoka/zigzag/releases/tag/v0.1.16)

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
