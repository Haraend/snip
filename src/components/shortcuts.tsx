import { Dialog, DialogBody, DialogContent, DialogHeader, DialogTitle } from "@/components/ui/dialog";
import { Kbd } from "@/components/ui/misc";

const mod = navigator.userAgent.includes("Mac") ? "⌘" : "Ctrl";

export const SHORTCUTS: [string[][], string][] = [
  [[["Space"], ["K"]], "Play / pause"],
  [[["J"], ["L"]], "Back / forward 5 s"],
  [[["←"], ["→"]], "Back / forward 1 s (Shift: 5 s)"],
  [[[","], ["."]], "Previous / next frame"],
  [[["I"], ["O"]], "Set in / out of the active segment at the playhead"],
  [[["Shift", "I"], ["Shift", "O"]], "Jump to in / out"],
  [[["P"]], "Play the active segment on a loop"],
  [[["N"]], "Add a segment at the playhead"],
  [[["Delete"], ["Backspace"]], "Delete the active segment"],
  [[["["], ["]"]], "Previous / next segment"],
  [[["M"]], "Mute"],
  [[["R"]], "Add the active segment to the reel"],
  [[["Shift", "R"]], "Add all segments to the reel"],
  [[[mod, "Shift", "R"]], "Export the reel"],
  [[["Alt", "←"], ["Alt", "→"]], "Move the selected piece earlier / later"],
  [[["Alt", "["], ["Alt", "]"]], "Previous / next piece (opens its source)"],
  [[["Alt", "U"]], "Update the piece from the current segment"],
  [[["Alt", "C"]], "Crossfade on / off"],
  [[["Alt", "Delete"], ["Alt", "Backspace"]], "Remove the selected piece"],
  [[["Alt", "Shift", "Delete"]], "Clear the reel"],
  [[[mod, "O"]], "Open a file"],
  [[[mod, "E"]], "Export"],
  [[[mod, "J"]], "Separate files / one file"],
  [[[mod, "Shift", "C"]], "Copy all exported files"],
  [[["?"]], "This list"],
];

export function ShortcutsDialog({ open, onOpenChange }: { open: boolean; onOpenChange: (v: boolean) => void }) {
  return (
    <Dialog open={open} onOpenChange={onOpenChange}>
      <DialogContent>
        <DialogHeader>
          <DialogTitle>Keyboard shortcuts</DialogTitle>
        </DialogHeader>
        <DialogBody className="pt-2">
          <div className="flex flex-col divide-y divide-line">
            {SHORTCUTS.map(([keys, label]) => (
              <div key={label} className="flex h-8 items-center justify-between gap-4">
                <span className="text-sm text-fg-muted">{label}</span>
                <span className="flex items-center gap-2">
                  {keys.map((combo, i) => (
                    <span key={combo.join("+")} className="flex items-center gap-1">
                      {i > 0 && <span className="text-2xs text-fg-faint">or</span>}
                      {combo.map((k) => (
                        <Kbd key={k}>{k}</Kbd>
                      ))}
                    </span>
                  ))}
                </span>
              </div>
            ))}
          </div>
        </DialogBody>
      </DialogContent>
    </Dialog>
  );
}
