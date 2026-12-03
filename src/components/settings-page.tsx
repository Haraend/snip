import { open } from "@tauri-apps/plugin-dialog";
import { openUrl } from "@tauri-apps/plugin-opener";
import { BookOpen, Download, ExternalLink, FolderOpen, FolderSearch, Keyboard, RefreshCw, RotateCcw } from "lucide-react";
import { useState } from "react";
import { toast } from "sonner";
import { DownloadProgress, locateFfmpeg, useFfmpegDownload } from "@/components/ffmpeg-setup";
import { Card, PageBody, PageHeader, Section } from "@/components/shell";
import { Button } from "@/components/ui/button";
import { SettingRow } from "@/components/ui/label";
import { Badge, Spinner } from "@/components/ui/misc";
import { Switch } from "@/components/ui/switch";
import { Segmented } from "@/components/ui/tabs";
import { parseHex, PRESETS, resolveAccent } from "@/lib/accent";
import { api, type AppInfo, errorText, type Settings, type ToolsStatus, type UpdateStatus } from "@/lib/api";
import { setAccentPref, type ThemePref, useAccent, useTheme } from "@/lib/theme";
import { cn } from "@/lib/utils";

const HW_NAMES: Record<string, string> = { nvenc: "NVIDIA", amf: "AMD", qsv: "Intel Quick Sync", videotoolbox: "VideoToolbox" };

const THEMES: { value: ThemePref; label: string }[] = [
  { value: "system", label: "System" },
  { value: "light", label: "Light" },
  { value: "dark", label: "Dark" },
];

const swatch = "size-5 shrink-0 rounded-full border border-line-strong";
const swatchRing = "outline-offset-2 data-[on=true]:outline-2 data-[on=true]:outline-fg";

function AccentPicker() {
  const pref = useAccent();
  const { resolved } = useTheme();
  const custom = !PRESETS.some((p) => p.id === pref);
  const customHex = parseHex(pref) ?? "#3e7bd8";
  return (
    <div className="flex flex-wrap items-center justify-end gap-2" role="radiogroup" aria-label="Accent colour">
      {PRESETS.map((p) => (
        <button
          key={p.id}
          type="button"
          role="radio"
          aria-checked={pref === p.id}
          aria-label={p.name}
          title={p.name}
          data-on={pref === p.id}
          className={cn(swatch, swatchRing)}
          style={{ background: resolveAccent(p.id, resolved).accent }}
          onClick={() => setAccentPref(p.id)}
        />
      ))}
      <label
        title="Custom"
        data-on={custom}
        className={cn("flex h-5 cursor-pointer items-center gap-1 rounded-full border border-line-strong py-0 pr-2 pl-0.5 text-xs text-fg-muted hover:text-fg has-[:focus-visible]:outline-2 has-[:focus-visible]:outline-offset-1 has-[:focus-visible]:outline-accent", swatchRing)}
      >
        <input
          type="color"
          aria-label="Custom colour"
          value={customHex}
          onChange={(e) => setAccentPref(e.target.value)}
          className="size-4 shrink-0 cursor-pointer appearance-none rounded-full border-0 bg-transparent p-0 outline-none [&::-moz-color-swatch]:rounded-full [&::-moz-color-swatch]:border-0 [&::-webkit-color-swatch]:rounded-full [&::-webkit-color-swatch]:border-0 [&::-webkit-color-swatch-wrapper]:p-0"
        />
        <span className="tabular">{custom ? customHex : "Custom"}</span>
      </label>
    </div>
  );
}

function UpdateRow({ version }: { version: string }) {
  const [busy, setBusy] = useState(false);
  const [res, setRes] = useState<UpdateStatus | string | null>(null);
  const check = async () => {
    setBusy(true);
    try {
      setRes(await api.checkUpdate());
    } catch (e) {
      setRes(errorText(e));
    }
    setBusy(false);
  };
  const text =
    res == null ? `Version ${version}` : typeof res === "string" ? res : res.available ? `${res.latest} available` : `${version} · up to date`;
  return (
    <SettingRow title={<span className={cn("tabular", typeof res === "string" && "text-danger")} data-selectable>{text}</span>}>
      {typeof res === "object" && res?.available && (
        <Button size="sm" onClick={() => void openUrl(res.url).catch((e) => toast.error(errorText(e)))}>
          <ExternalLink />
          Release page
        </Button>
      )}
      <Button size="sm" disabled={busy} onClick={() => void check()}>
        {busy ? <Spinner /> : <RefreshCw />}
        Check for updates
      </Button>
    </SettingRow>
  );
}

export function SettingsPage({
  info,
  tools,
  onSave,
  onRecheck,
  onShortcuts,
  onGuide,
}: {
  info: AppInfo;
  tools: ToolsStatus | null;
  onSave: (s: Settings) => Promise<void>;
  onRecheck: () => Promise<void>;
  onShortcuts: () => void;
  onGuide: () => void;
}) {
  const s = info.settings;
  const save = (patch: Partial<Settings>) => onSave({ ...s, ...patch }).catch((e) => toast.error(errorText(e)));
  const dl = useFfmpegDownload(async () => {
    await onRecheck();
    toast.success("ffmpeg installed");
  });
  const theme = useTheme();
  const hw = [...new Set((tools?.hardware ?? []).map((e) => HW_NAMES[e.split("_").pop() ?? ""] ?? e))];

  return (
    <>
      <PageHeader title="Settings" />
      <PageBody>
        <div className="mx-auto flex max-w-2xl flex-col gap-6">
          <Section title="Appearance">
            <Card>
              <SettingRow title="Theme">
                <Segmented value={theme.pref} onValueChange={theme.setPref} options={THEMES} />
              </SettingRow>
              <SettingRow title="Accent colour">
                <AccentPicker />
              </SettingRow>
            </Card>
          </Section>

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
              <SettingRow title="Copy file to clipboard after export">
                <Switch checked={s.copyOnFinish} onCheckedChange={(v) => void save({ copyOnFinish: v })} />
              </SettingRow>
            </Card>
          </Section>

          <Section title="Encoding">
            <Card>
              <SettingRow title="GPU encoding" description={hw.length ? hw.join(", ") : "None detected"}>
                <Switch checked={s.gpu && hw.length > 0} disabled={hw.length === 0} onCheckedChange={(v) => void save({ gpu: v })} />
              </SettingRow>
            </Card>
          </Section>

          <Section title="ffmpeg">
            <Card>
              <SettingRow
                title={
                  <span className="flex items-center gap-2">
                    {tools?.ok ? `ffmpeg ${tools.version}` : "ffmpeg not found"}
                    {tools?.source && <Badge>{{ custom: "Custom", managed: "Downloaded", system: "System" }[tools.source]}</Badge>}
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
                {tools?.canDownload && !dl.busy && (
                  <Button size="sm" onClick={() => void dl.start()}>
                    <Download />
                    Download
                  </Button>
                )}
              </SettingRow>
              {dl.busy && (
                <div className="flex justify-end py-2">
                  <DownloadProgress progress={dl.progress} onCancel={dl.cancel} />
                </div>
              )}
              {dl.error && <div className="py-2 text-xs text-danger" data-selectable>{dl.error}</div>}
            </Card>
          </Section>

          <Section title="About">
            <Card>
              <SettingRow title="Guide">
                <Button size="sm" onClick={onGuide}>
                  <BookOpen />
                  Open
                </Button>
              </SettingRow>
              <SettingRow title="Keyboard shortcuts">
                <Button size="sm" onClick={onShortcuts}>
                  <Keyboard />
                  Show
                </Button>
              </SettingRow>
              <UpdateRow version={info.version} />
              <SettingRow title="Check for updates on start">
                <Switch checked={s.checkUpdatesOnStart} onCheckedChange={(v) => void save({ checkUpdatesOnStart: v })} />
              </SettingRow>
            </Card>
          </Section>
        </div>
      </PageBody>
    </>
  );
}
