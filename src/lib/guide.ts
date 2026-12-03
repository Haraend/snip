/** The in-app guide. Text in backticks is a key or an on-screen label and is drawn as a key cap. */
export type GuideBlock =
  | { kind: "p"; text: string }
  | { kind: "steps"; items: string[] }
  | { kind: "keys"; rows: [keys: string, action: string][] };

export interface GuideSection {
  id: string;
  title: string;
  blocks: GuideBlock[];
}

export const GUIDE: GuideSection[] = [
  {
    id: "open",
    title: "Open a clip",
    blocks: [
      {
        kind: "p",
        text: "The sidebar lists your pinned folders and Exports. By default, Snip pins your system Videos folder. Click a folder to see its clips in the clip list.",
      },
      {
        kind: "steps",
        items: [
          "Click a clip in the clip list to open it.",
          "Click Add folder in the sidebar, or press `Ctrl+Shift+N`, to pin another folder.",
          "Click Open in the top bar, or press `Ctrl+O`, to pick a clip from disk.",
          "Drag a clip from your file manager and drop it onto the Snip window.",
          "In Windows, double-click a video file when Snip is its default app.",
        ],
      },
      {
        kind: "p",
        text: "When you open a clip outside your pinned folders, Snip shows its folder in the sidebar. Click Pin to sidebar, or press `Ctrl+Shift+P`, to keep it there. Press `Ctrl+1…9` for pinned folders and `Ctrl+0` for Exports.",
      },
    ],
  },
  {
    id: "play",
    title: "Play and move through a clip",
    blocks: [
      {
        kind: "p",
        text: "Click the player or press `Space` or `K` to play and pause. Click or drag on the timeline to move the playhead. Hover over the timeline to preview a frame and its time.",
      },
      {
        kind: "steps",
        items: [
          "Press `←` or `→` to jump 1 second, or hold `Shift` to jump 5 seconds.",
          "Press `J` or `L` to jump back or forward 5 seconds.",
          "Press `,` or `.` to step one frame back or forward.",
          "Press `Home` or `End` to jump to the start or end of the clip.",
          "Press `↑` or `↓` to change player volume, or press `M` to mute.",
          "Press `P` to play the active segment on a loop.",
          "Press `Ctrl+Shift+S`, or click Save frame, to save the current frame as a PNG.",
        ],
      },
    ],
  },
  {
    id: "trim",
    title: "Trim a clip",
    blocks: [
      {
        kind: "p",
        text: "Every clip starts as one full-length segment. Set the in point and the out point to keep the part you want.",
      },
      {
        kind: "steps",
        items: [
          "Move the playhead to the start and press `I`, or click Set in.",
          "Move the playhead to the end and press `O`, or click Set out.",
          "Drag the left or right handle on the timeline to move either edge.",
          "Press `Shift+I` or `Shift+O` to jump to the in point or out point.",
          "Drag the top grip on a segment to move it without changing its length.",
          "Press `Ctrl+←` or `Ctrl+→` to move the segment 1 second, or add `Shift` for 1 frame.",
          "Press `D`, type a length such as 10, 10.5, or 1:30, and press `Enter`.",
        ],
      },
      {
        kind: "p",
        text: "Typing a length keeps the segment start and moves the end. If the segment hits the clip end or the next segment, Snip pulls the start back. Press `Esc` to cancel.",
      },
    ],
  },
  {
    id: "segments",
    title: "Several segments from one clip",
    blocks: [
      {
        kind: "p",
        text: "A clip can hold several segments in time order without overlap. Snip remembers each clip's segments until you close the app.",
      },
      {
        kind: "steps",
        items: [
          "Move the playhead and press `N`, or click Add segment, to add a segment.",
          "Click a segment on the timeline or in the strip below it to make it active.",
          "Press `[` or `]` to jump to the previous or next segment.",
          "Press `Delete` or `Backspace` to remove the active segment.",
          "Choose Split or Join in the export bar, or press `Ctrl+J`.",
        ],
      },
      {
        kind: "p",
        text: "If the playhead sits inside a segment, `N` splits that segment into two. Snip always keeps at least one segment.",
      },
      {
        kind: "p",
        text: "Split exports one file per segment, and a size goal applies to each file. Join combines all segments into one file, and a size goal applies to the whole file. With Join active, the button next to the switch shows the transition, such as Cut. Click it to pick another one.",
      },
    ],
  },
  {
    id: "reel",
    title: "The reel",
    blocks: [
      {
        kind: "p",
        text: "The reel joins segments from several clips into one exported file. It uses each clip's current segments, so you can trim any clip before or after you add it. A clip with one full-length segment exports whole.",
      },
      {
        kind: "steps",
        items: [
          "Open a clip and press `R`, or click Add to reel, to add or remove it.",
          "Click a chip in the reel strip above the timeline, or press `Alt+[` or `Alt+]`, to open that clip.",
          "Press `Alt+←` or `Alt+→` to move the selected clip earlier or later.",
          "Click the transition button in the reel strip. It shows the current style, such as Cut.",
          "Click Export reel, or press `Ctrl+Shift+R`, to export the reel.",
        ],
      },
      {
        kind: "p",
        text: "Transition styles are Cut, Crossfade, Dip to black, Flash, Whip, Zoom, and Glitch. Press `Alt+C` or `Alt+Shift+C` to step through them. Set Length in seconds, and pick Between videos or Every segment.",
      },
      {
        kind: "p",
        text: "For every style except Cut and Glitch, each segment at a transition must be at least twice as long as the transition. Transitions do not work with Original quality, because they make new frames. While the reel has clips, Export clip exports only the open clip.",
      },
      {
        kind: "p",
        text: "Press `Alt+Delete` to remove the selected clip, or `Alt+Shift+Delete` to clear the reel. Closing Snip also clears the reel.",
      },
    ],
  },
  {
    id: "export",
    title: "Export",
    blocks: [
      {
        kind: "p",
        text: "The export bar holds your goal, format, resolution, aspect ratio, frame rate, audio tracks, and file name. Snip shows the planned size and settings before you export.",
      },
      {
        kind: "steps",
        items: [
          "Choose a goal in the export bar.",
          "Choose a format, resolution, and frame rate, or leave Resolution and Frame rate on Auto.",
          "Press `F2` to edit the file name.",
          "Click Export settings, or press `Ctrl+,`, for all Video, Audio, Effects, Output, and Presets options.",
          "Click Export, or press `Ctrl+E`, to start the export.",
        ],
      },
      {
        kind: "p",
        text: "Size goals include Under 10 MB, other limits from 8 to 500 MB, and Custom size. Snip picks a bitrate that fits under the limit. If the file is too large, Snip encodes it again at a lower bitrate.",
      },
      {
        kind: "p",
        text: "High quality, Medium quality, and Low quality use constant quality. Visually lossless keeps the source resolution and frame rate at a quality (CRF 16) where you see no difference. The files are large. In Export settings, Rate control also offers an exact CRF number or a target Bitrate.",
      },
      {
        kind: "p",
        text: "Original quality copies the video stream without re-encoding. Cuts start at the keyframe before your in point, so they can start slightly early.",
      },
      {
        kind: "p",
        text: "Original quality cannot change format, resolution, frame rate, aspect ratio, rotate, or flip because those need re-encoding. It also cannot apply crop, speed, volume, effects, or transitions. When a clip fits a size goal without changes, click No re-encode or press `Ctrl+Shift+E`.",
      },
      {
        kind: "p",
        text: "Snip saves exports in the Snip folder inside Videos by default and never overwrites existing files. By default, it copies finished files to your clipboard. Press `Ctrl+Shift+C` to copy exported files, or `Ctrl+Shift+O` to open the export folder.",
      },
    ],
  },
  {
    id: "shape",
    title: "Shape of the picture",
    blocks: [
      {
        kind: "p",
        text: "Set the aspect ratio to 16:9, 21:9, 4:3, 1:1, 4:5, 9:16, or a custom ratio. Press `A` or `Shift+A` to step through the preset ratios, or choose one in the export bar.",
      },
      {
        kind: "p",
        text: "Crop cuts the picture to the new shape. Blur keeps the whole picture over a blurred copy of itself. Press `B` to switch between Crop and Blur.",
      },
      {
        kind: "p",
        text: "With Crop active, Snip draws the crop frame on the picture and dims the cut-out area.",
      },
      {
        kind: "steps",
        items: [
          "Drag the crop frame to move it, or press `Alt+Shift+←`, `Alt+Shift+→`, `Alt+Shift+↑`, or `Alt+Shift+↓`.",
          "Drag a corner to zoom in or out, or press `+` and `-`.",
          "The crop frame snaps to the centre on each axis while you drag it. Hold `Ctrl` (`Cmd` on macOS) to turn that off.",
          "Double-click the crop frame, or press `0`, to centre it and reset the zoom.",
          "Press `C` to hide or show the crop frame.",
        ],
      },
      {
        kind: "p",
        text: "In Export settings under Video, type X, Y, and Zoom values, or set Rotate, Flip, and Crop. Aspect ratio does not work with Original quality or audio-only formats.",
      },
    ],
  },
  {
    id: "sound",
    title: "Sound",
    blocks: [
      {
        kind: "p",
        text: "By default, Snip exports every audio track in the open clip. If you untick every track, the export has no sound. A reel always uses all audio tracks of each clip.",
      },
      {
        kind: "steps",
        items: [
          "Click the audio tracks menu in the export bar, or press `T`.",
          "Tick or untick each track, or click All tracks to tick or clear all of them.",
          "Choose Mix into one or Separate tracks at the bottom of the menu, or press `Shift+T`.",
          "Click outside the menu or press `Esc` to close it.",
        ],
      },
      {
        kind: "p",
        text: "Mix into one combines the ticked tracks into a single track. Separate tracks keeps each ticked track apart in the exported file. MP3 and M4A hold only one track, so they always mix.",
      },
      {
        kind: "p",
        text: "Each segment also has its own export volume from 0% to 200%. Click Segment export volume in the player bar, or press `Shift+M` to mute the segment. Export settings under Audio adds Codec, Bitrate, Channels, Gain, and Normalise loudness.",
      },
    ],
  },
  {
    id: "speed-effects",
    title: "Speed and effects",
    blocks: [
      {
        kind: "p",
        text: "Each segment has its own speed from 0.25× to 4×. Playback previews the segment at its chosen speed, and splitting a segment keeps its speed on both halves.",
      },
      {
        kind: "steps",
        items: [
          "Click the speed button in the player bar to pick 0.25×, 0.5×, 0.75×, 1×, 1.5×, 2×, or 4×.",
          "Press `Shift+,` to step the speed down, or `Shift+.` to step it up.",
          "Open Export settings with `Ctrl+,` and switch to the Effects tab.",
          "Type seconds for Fade in or Fade out, or switch on Cinematic bars, Colour boost, or Sharpen.",
        ],
      },
      {
        kind: "p",
        text: "When any effect is on, the Export settings button shows FX and the effect count. Saved presets keep your effects. Effects do not work with Original quality, and picture effects do not work with MP3 or M4A.",
      },
    ],
  },
  {
    id: "queue",
    title: "The queue",
    blocks: [
      {
        kind: "p",
        text: "Every export joins the queue and runs one job at a time in order. Keep editing or add more exports while a job runs. The sidebar shows how many jobs are not finished.",
      },
      {
        kind: "steps",
        items: [
          "Click Queue in the sidebar, or press `Ctrl+Shift+Q`, to open or close the queue.",
          "Click Pause or Resume, or press `P`, to pause or resume waiting jobs.",
          "Click a job, or press `↑` and `↓`, to focus it.",
          "Press `Shift+↑` or `Shift+↓` to move a waiting job up or down.",
          "Press `Delete` or `Backspace` to cancel a job that runs or waits, or to remove a finished job.",
          "Press `R` to retry a failed or cancelled job, or `Shift+Delete` to clear finished jobs.",
        ],
      },
      {
        kind: "p",
        text: "On a finished job, press `Enter` to open, `Ctrl+C` to copy, or `Ctrl+Shift+Enter` to show in folder. Press `Ctrl+Shift+X` in the player to cancel the running job. Closing Snip clears the queue and asks before quitting if jobs still run or wait.",
      },
    ],
  },
  {
    id: "clip-list",
    title: "The clip list",
    blocks: [
      {
        kind: "p",
        text: "Press `Ctrl+B` to show or hide the clip list, and `Ctrl+F` to filter clips across subfolders. Use Sort by (`Ctrl+Shift+L`) and `Ctrl+Shift+D` to change the sort order. Press `F5` to refresh.",
      },
      {
        kind: "steps",
        items: [
          "Right-click a clip, click its three dots, or press `Shift+F10`, to open the clip menu.",
          "Choose Rename, or press `F2` in the list, to edit a clip's name.",
          "Choose Move to folder…, or press `Ctrl+Shift+M`, to move a clip.",
          "Choose Move to trash, or press `Ctrl+Delete`, to move a clip to the trash.",
          "Hold `Ctrl` and click clips, or press `X`, to select several clips.",
          "Hold `Shift` and click to select a range, or press `Ctrl+A` for all visible clips.",
          "Press `Esc` to clear the selection.",
        ],
      },
      {
        kind: "p",
        text: "The clip menu also has Open in default player, Add to reel, Add to queue, Copy file, Copy path, and Show in folder. A plain click opens a clip and keeps your selection. In Exports, `Delete` alone also moves clips to the trash. When you rename or move an open clip, Snip keeps it open and updates the reel.",
      },
      {
        kind: "p",
        text: "When you select clips, a bottom bar offers Clear, More actions, and Add to queue (`Ctrl+Shift+B`). Add to queue adds one job for each selected clip, whole, with your current export settings. Right-click a selected clip to open the menu for the whole selection. Snip asks before it moves several clips to the trash.",
      },
    ],
  },
  {
    id: "undo",
    title: "Undo and redo",
    blocks: [
      {
        kind: "p",
        text: "Undo covers segment edits, reel changes, and crop frame edits. Snip keeps up to 100 steps in memory until you close the app.",
      },
      {
        kind: "steps",
        items: [
          "Press `Ctrl+Z`, or click Undo in the player bar, to undo the last step.",
          "Press `Ctrl+Y` or `Ctrl+Shift+Z`, or click Redo, to apply it again.",
        ],
      },
      {
        kind: "p",
        text: "A drag counts as one step, and repeated nudges within 0.6 seconds merge into one step. Undo reverses the last step for the open clip, the reel, or the crop frame. Steps for other clips wait until you open that clip. Text fields keep their own undo.",
      },
    ],
  },
  {
    id: "ffmpeg-updates",
    title: "ffmpeg and updates",
    blocks: [
      {
        kind: "p",
        text: "Snip needs ffmpeg and ffprobe to read and export clips. It checks the custom path in Settings, its own downloaded copy, and then your system PATH.",
      },
      {
        kind: "steps",
        items: [
          "Click Download on the first-run screen if Snip finds no ffmpeg, or click Locate… to pick one.",
          "Open Settings with `Ctrl+Shift+,` to change the ffmpeg path or download a copy later.",
          "Click Check for updates under Settings, About to check for a newer Snip release.",
          "Switch on Check for updates on start if you want Snip to check once at launch.",
        ],
      },
      {
        kind: "p",
        text: "If a newer release exists, Snip shows a Release page button that opens GitHub in your browser. Snip never downloads or installs app updates on its own.",
      },
      {
        kind: "p",
        text: "By default, Snip sends nothing to the internet and collects no usage data. Clicking Download gets ffmpeg over HTTPS from gyan.dev on Windows, martin-riedl.de on macOS, or johnvansickle.com on Linux. Checking for updates sends one HTTPS request to GitHub with only your Snip version.",
      },
    ],
  },
  {
    id: "shortcuts",
    title: "Most-used shortcuts",
    blocks: [
      {
        kind: "p",
        text: "On macOS, use `Cmd` instead of `Ctrl`. Single-key shortcuts do nothing while you type in a text field.",
      },
      {
        kind: "keys",
        rows: [
          ["`Space`, `K`", "Play or pause"],
          ["`←` / `→`", "Back or forward 1 s"],
          ["`,` / `.`", "Previous or next frame"],
          ["`I` / `O`", "Set in or out point"],
          ["`P`", "Play the selection on a loop"],
          ["`N`", "Add a segment at the playhead"],
          ["`Ctrl+Z`", "Undo (segments, reel, crop frame)"],
          ["`R`", "Add or remove the open clip in the reel"],
          ["`Ctrl+E`", "Export"],
          ["`Ctrl+Shift+R`", "Export the reel"],
          ["`Ctrl+,`", "Export settings"],
          ["`Ctrl+Shift+Q`", "Open or close the queue"],
          ["`Ctrl+B`", "Show or hide the clip list"],
          ["`Ctrl+O`", "Open a file"],
          ["`F1`", "Open or close this guide"],
        ],
      },
      {
        kind: "p",
        text: "Press `?` for the full list. It is also under Settings, About, Keyboard shortcuts.",
      },
    ],
  },
];
