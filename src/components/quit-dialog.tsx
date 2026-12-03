import { listen } from "@tauri-apps/api/event";
import { useEffect, useRef, useState } from "react";
import { toast } from "sonner";
import { Button } from "@/components/ui/button";
import { Dialog, DialogBody, DialogContent, DialogFooter, DialogHeader, DialogTitle } from "@/components/ui/dialog";
import { api, errorText, type QueueJob } from "@/lib/api";
import { isFinished } from "@/lib/queue";

const STATE = { waiting: "Waiting", running: "Running" } as const;

/** Shown when the window is closed while exports wait or run. */
export function QuitDialog({ jobs }: { jobs: QueueJob[] }) {
  const [open, setOpen] = useState(false);
  const keep = useRef<HTMLButtonElement>(null);
  useEffect(() => {
    const un = listen("quit-requested", () => setOpen(true));
    return () => void un.then((f) => f());
  }, []);
  const pending = jobs.filter((j) => !isFinished(j));
  // The last job ended while the dialog was open: nothing left to lose.
  useEffect(() => {
    if (open && pending.length === 0) setOpen(false);
  }, [open, pending.length]);
  return (
    <Dialog open={open} onOpenChange={setOpen}>
      <DialogContent
        hideClose
        onOpenAutoFocus={(e) => {
          e.preventDefault();
          keep.current?.focus();
        }}
      >
        <DialogHeader>
          <DialogTitle>Exports in progress</DialogTitle>
        </DialogHeader>
        <DialogBody className="flex flex-col divide-y divide-line border-y border-line p-0 mt-3">
          {pending.map((j) => (
            <div key={j.id} className="flex h-8 min-w-0 items-center gap-3 px-4">
              <span className="min-w-0 flex-1 truncate text-sm text-fg" title={j.name}>
                {j.name}
              </span>
              <span className="shrink-0 text-xs text-fg-muted">{STATE[j.state as keyof typeof STATE]}</span>
            </div>
          ))}
        </DialogBody>
        <DialogFooter>
          <Button variant="danger-ghost" onClick={() => void api.quitApp().catch((e) => toast.error(errorText(e)))}>
            Quit
          </Button>
          <Button ref={keep} variant="primary" onClick={() => setOpen(false)}>
            Keep exporting
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}
