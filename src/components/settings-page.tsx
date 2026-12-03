import { open } from "@tauri-apps/plugin-dialog";
import { Download, FolderOpen, FolderSearch, Keyboard, RotateCcw } from "lucide-react";
import { toast } from "sonner";
import { DownloadProgress, locateFfmpeg, useFfmpegDownload } from "@/components/ffmpeg-setup";
import { Card, PageBody, PageHeader, Section } from "@/components/shell";
import { Button } from "@/components/ui/button";
import { SettingRow } from "@/components/ui/label";
import { Badge } from "@/components/ui/misc";
import { Switch } from "@/components/ui/switch";
import { api, type AppInfo, errorText, type Settings, type ToolsStatus } from "@/lib/api";

const HW_NAMES: Record<string, string> = { nvenc: "NVIDIA", amf: "AMD", qsv: "Intel Quick Sync", videotoolbox: "VideoToolbox" };

export function SettingsPage({
  info,
  tools,
  onSave,
  onRecheck,
  onShortcuts,
}: {
  info: AppInfo;
  tools: ToolsStatus | null;
  onSave: (s: Settings) => Promise<void>;
  onRecheck: () => Promise<void>;
  onShortcuts: () => void;
}) {
  const s = info.settings;
  const save = (patch: Partial<Settings>) => onSave({ ...s, ...patch }).catch((e) => toast.error(errorText(e)));
  const dl = useFfmpegDownload(async () => {
    await onRecheck();
    toast.success("ffmpeg is ready");
  });
  const hw = [...new Set((tools?.hardware ?? []).map((e) => HW_NAMES[e.split("_").pop() ?? ""] ?? e))];

  return (
    <>
      <PageHeader title="Settings" />
      <PageBody>
        <div className="mx-auto flex max-w-2xl flex-col gap-6">
          <Section title="Exports">
            <Card>
              <SettingRow title="Export folder" description={<span className="break-all" data-selectable>{info.exportDir}</span>}>
                {s.outputDir && (
                  <Button variant="ghost" size="sm" onClick={() => void save({ outputDir: null })}>
                    <RotateCcw />
                    Default
                  </Button>
                )}
                <Button
                  size="sm"
                  onClick={async () => {
                    const dir = await open({ directory: true, title: "Export folder" });
                    if (typeof dir === "string") await save({ outputDir: dir });
                  }}
                >
                  Change…
                </Button>
                <Button variant="ghost" size="icon-sm" aria-label="Open export folder" onClick={() => void api.ensureDir(info.exportDir).then(() => api.openPath(info.exportDir)).catch((e) => toast.error(errorText(e)))}>
                  <FolderOpen />
                </Button>
              </SettingRow>
              <SettingRow title="Copy the file to the clipboard when an export finishes" description="Then paste it straight into Discord with Ctrl+V.">
                <Switch checked={s.copyOnFinish} onCheckedChange={(v) => void save({ copyOnFinish: v })} />
              </SettingRow>
            </Card>
          </Section>

          <Section title="Encoding">
            <Card>
              <SettingRow
                title="Use the GPU when it can"
                description={
                  hw.length
                    ? `Working: ${hw.join(", ")}. H.264 and H.265 exports use it; Snip switches to the CPU if it fails.`
                    : "No working GPU encoder was found, so exports use the CPU."
                }
              >
                <Switch checked={s.gpu && hw.length > 0} disabled={hw.length === 0} onCheckedChange={(v) => void save({ gpu: v })} />
              </SettingRow>
            </Card>
          </Section>

          <Section title="ffmpeg">
            <Card>
              <SettingRow
                title={
                  <span className="flex items-center gap-2">
                    {tools?.ok ? `Version ${tools.version}` : "Not found"}
                    {tools?.source && <Badge>{{ custom: "Chosen by you", managed: "Downloaded by Snip", system: "Installed on this computer" }[tools.source]}</Badge>}
                  </span>
                }
                description={<span className="break-all" data-selectable>{tools?.ffmpeg ?? tools?.error ?? ""}</span>}
              >
                {s.ffmpegPath && (
                  <Button variant="ghost" size="sm" onClick={() => void save({ ffmpegPath: null }).then(onRecheck)}>
                    <RotateCcw />
                    Automatic
                  </Button>
                )}
                <Button
                  size="sm"
                  onClick={async () => {
                    const p = await locateFfmpeg(info.os);
                    if (p) await save({ ffmpegPath: p }).then(onRecheck);
                  }}
                >
                  <FolderSearch />
                  Locate…
                </Button>
              </SettingRow>
              {tools?.canDownload && (
                <SettingRow
                  title={tools.source === "managed" ? "Update ffmpeg" : "Download ffmpeg for Snip"}
                  description={`Latest release from ${tools.downloadSource}, kept in Snip's own folder.`}
                >
                  {dl.busy ? (
                    <DownloadProgress progress={dl.progress} onCancel={dl.cancel} />
                  ) : (
                    <Button size="sm" onClick={() => void dl.start()}>
                      <Download />
                      Download
                    </Button>
                  )}
                </SettingRow>
              )}
              {dl.error && <div className="py-2 text-xs text-danger" data-selectable>{dl.error}</div>}
            </Card>
          </Section>

          <Section title="Other">
            <Card>
              <SettingRow title="Keyboard shortcuts">
                <Button size="sm" onClick={onShortcuts}>
                  <Keyboard />
                  Show
                </Button>
              </SettingRow>
              <SettingRow title="Version" description="Snip, part of tinytools">
                <span className="text-xs text-fg-muted tabular">{info.version}</span>
              </SettingRow>
            </Card>
          </Section>
        </div>
      </PageBody>
    </>
  );
}
