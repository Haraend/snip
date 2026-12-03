import { Dialog, DialogBody, DialogContent, DialogHeader, DialogTitle } from "@/components/ui/dialog";
import { Kbd } from "@/components/ui/misc";

const mod = navigator.userAgent.includes("Mac") ? "⌘" : "Ctrl";

type Entry = [string[][], string];

export const SHORTCUT_GROUPS: { title: string; items: Entry[] }[] = [
  {
    title: "Playback",
    items: [
      [[["Space"], ["K"]], "Play / pause"],
      [[["J"], ["L"]], "Back / forward 5 s"],
      [[["←"], ["→"]], "Back / forward 1 s (Shift: 5 s)"],
      [[[","], ["."]], "Previous / next frame"],
      [[["Home"], ["End"]], "Jump to start / end"],
      [[["↑"], ["↓"]], "Volume up / down"],
      [[["M"]], "Mute"],
      [[[mod, "Shift", "S"]], "Save the frame as PNG"],
    ],
  },
  {
    title: "Trim",
    items: [
      [[["I"], ["O"]], "Set in / out"],
      [[["Shift", "I"], ["Shift", "O"]], "Jump to in / out"],
      [[["P"]], "Play the selection on a loop"],
    ],
  },
  {
    title: "Segments",
    items: [
      [[[mod, "Z"]], "Undo (segments, reel, crop frame)"],
      [[[mod, "Y"], [mod, "Shift", "Z"]], "Redo"],
      [[["N"]], "Add a segment at the playhead"],
      [[["Delete"], ["Backspace"]], "Delete the active segment"],
      [[["["], ["]"]], "Previous / next segment"],
      [[[mod, "←"], [mod, "→"]], "Move the segment 1 s (Shift: 1 frame)"],
      [[["D"]], "Type the segment length"],
      [[["Shift", ","], ["Shift", "."]], "Segment speed down / up"],
      [[["Shift", "M"]], "Mute / unmute the segment's export audio"],
      [[[mod, "J"]], "Separate files / one file"],
    ],
  },
  {
    title: "Export",
    items: [
      [[[mod, "E"]], "Export"],
      [[[mod, "Shift", "E"]], "Export without re-encoding"],
      [[[mod, ","]], "Export settings"],
      [[["T"]], "Audio tracks"],
      [[["Shift", "T"]], "Mix tracks into one / keep them separate"],
      [[["A"], ["Shift", "A"]], "Next / previous aspect ratio"],
      [[["B"]], "Aspect fill: crop / blur"],
      [[["C"]], "Show / hide the crop frame"],
      [[["Alt", "Shift", "←"], ["Alt", "Shift", "→"]], "Move the crop frame left / right"],
      [[["Alt", "Shift", "↑"], ["Alt", "Shift", "↓"]], "Move the crop frame up / down"],
      [[["+"], ["-"]], "Zoom the crop frame in / out"],
      [[["0"]], "Centre the crop frame"],
      [[[mod]], "Hold while dragging the crop frame: no snapping"],
      [[["F2"]], "File name"],
      [[[mod, "Shift", "O"]], "Open the export folder"],
      [[[mod, "Shift", "C"]], "Copy all exported files"],
      [[[mod, "Shift", "X"]], "Cancel the running export"],
    ],
  },
  {
    title: "Queue",
    items: [
      [[[mod, "Shift", "Q"]], "Open / close the queue"],
      [[["↑"], ["↓"]], "Previous / next job"],
      [[["Shift", "↑"], ["Shift", "↓"]], "Move the job up / down"],
      [[["Delete"], ["Backspace"]], "Cancel the job, or remove it when finished"],
      [[["Shift", "Delete"]], "Clear finished jobs"],
      [[["R"]], "Retry a failed or cancelled job"],
      [[["P"]], "Pause / resume the queue"],
      [[["Enter"]], "Open the file"],
      [[[mod, "C"]], "Copy the file(s)"],
      [[[mod, "Shift", "Enter"]], "Show in folder"],
    ],
  },
  {
    title: "Reel",
    items: [
      [[["R"]], "Add the open video, or remove it"],
      [[[mod, "Shift", "R"]], "Export the reel"],
      [[["Alt", "←"], ["Alt", "→"]], "Move the video earlier / later"],
      [[["Alt", "["], ["Alt", "]"]], "Previous / next video"],
      [[["Alt", "C"], ["Alt", "Shift", "C"]], "Next / previous transition"],
      [[["Alt", "Delete"]], "Remove the video"],
      [[["Alt", "Shift", "Delete"]], "Clear the reel"],
    ],
  },
  {
    title: "Clip list",
    items: [
      [[[mod, "B"]], "Show / hide the list"],
      [[[mod, "F"]], "Filter (Esc: back to the player)"],
      [[[mod, "↓"], [mod, "↑"]], "Open next / previous clip"],
      [[["↑"], ["↓"]], "Move in the list (focused)"],
      [[["←"], ["→"]], "Collapse / expand a folder (on a clip: seek)"],
      [[["Enter"]], "Open the clip"],
      [[[mod, "Enter"]], "Open in the default player"],
      [[["Shift", "click"]], "Select the clips from the last one clicked"],
      [[[mod, "click"], ["X"]], "Select / deselect the clip"],
      [[[mod, "A"]], "Select every clip in the list"],
      [[["Esc"]], "Clear the selection"],
      [[["Shift", "F10"], ["Menu"]], "Clip menu"],
      [[["F2"]], "Rename the clip (Enter: save, Esc: cancel)"],
      [[["Shift", "R"]], "Add the clip(s) to the reel"],
      [[[mod, "Shift", "B"]], "Add the clip(s) to the queue"],
      [[[mod, "C"]], "Copy the file(s)"],
      [[[mod, "Alt", "C"]], "Copy the path(s)"],
      [[[mod, "Shift", "Enter"]], "Show in folder"],
      [[[mod, "Shift", "M"]], "Move to a folder"],
      [[[mod, "Delete"]], "Move to the trash"],
      [[["Delete"]], "Move to the trash (in Exports)"],
      [[[mod, "Shift", "L"]], "Sort by"],
      [[[mod, "Shift", "D"]], "Ascending / descending"],
      [[["F5"]], "Refresh"],
    ],
  },
  {
    title: "App",
    items: [
      [[[mod, "O"]], "Open a file"],
      [[[mod, "Shift", "N"]], "Add a folder"],
      [[[mod, "1…9"]], "Go to a pinned folder"],
      [[[mod, "0"]], "Go to Exports"],
      [[[mod, "Shift", ","]], "Settings"],
      [[["F1"]], "Guide"],
      [[[mod, "Shift", "P"]], "Pin / unpin the folder"],
      [[[mod, "Shift", "T"]], "Theme: system / light / dark"],
      [[["?"]], "This list"],
    ],
  },
];

export function ShortcutsDialog({ open, onOpenChange }: { open: boolean; onOpenChange: (v: boolean) => void }) {
  return (
    <Dialog open={open} onOpenChange={onOpenChange}>
      <DialogContent className="max-w-3xl">
        <DialogHeader>
          <DialogTitle>Keyboard shortcuts</DialogTitle>
        </DialogHeader>
        <DialogBody className="pt-3 md:columns-2 md:gap-x-6">
          {SHORTCUT_GROUPS.map((g) => (
            <section key={g.title} className="mb-4 flex min-w-0 break-inside-avoid flex-col">
              <h3 className="pb-1 text-xs font-semibold text-fg-muted">{g.title}</h3>
              <div className="flex flex-col divide-y divide-line border-t border-line">
                {g.items.map(([keys, label]) => (
                  <div key={label} className="flex h-7 items-center justify-between gap-3">
                    <span className="min-w-0 truncate text-xs text-fg-muted" title={label}>
                      {label}
                    </span>
                    <span className="flex shrink-0 items-center gap-2">
                      {keys.map((combo, i) => (
                        <span key={combo.join("+")} className="flex items-center gap-0.5">
                          {i > 0 && <span className="pr-1 text-2xs text-fg-faint">or</span>}
                          {combo.map((k) => (
                            <Kbd key={k}>{k}</Kbd>
                          ))}
                        </span>
                      ))}
                    </span>
                  </div>
                ))}
              </div>
            </section>
          ))}
        </DialogBody>
      </DialogContent>
    </Dialog>
  );
}
