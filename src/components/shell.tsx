import { Monitor, Moon, Sun } from "lucide-react";
import type * as React from "react";
import { useTheme } from "@/lib/theme";
import { cn } from "@/lib/utils";
import { Segmented } from "./ui/tabs";

/**
 * App layout: fixed sidebar on the left (app background), content panel on the right.
 *
 *   <AppShell sidebar={<Sidebar>...</Sidebar>}>
 *     <PageHeader title="Downloads" actions={...} />
 *     <PageBody>...</PageBody>
 *   </AppShell>
 */
export function AppShell({ sidebar, children }: { sidebar: React.ReactNode; children: React.ReactNode }) {
  return (
    <div className="flex h-full bg-app text-fg">
      {sidebar}
      <main className="flex min-w-0 flex-1 flex-col border-l border-line bg-panel">{children}</main>
    </div>
  );
}

export function Sidebar({ className, children }: { className?: string; children: React.ReactNode }) {
  return <aside className={cn("flex w-52 shrink-0 flex-col", className)}>{children}</aside>;
}

/** App identity at the top of the sidebar. `icon` is a lucide icon element. */
export function SidebarHeader({ icon, logo, name, trailing }: { icon?: React.ReactNode; logo?: string; name: string; trailing?: React.ReactNode }) {
  return (
    <div className="flex h-11 shrink-0 items-center gap-2 px-3">
      {logo ? (
        <img src={logo} alt="" draggable={false} className="size-5" />
      ) : (
        <span className="flex size-5 items-center justify-center rounded-sm bg-accent text-accent-fg [&_svg]:size-3">{icon}</span>
      )}
      <span className="flex-1 truncate text-sm font-semibold">{name}</span>
      {trailing}
    </div>
  );
}

export function SidebarSection({ label, children, className }: { label?: string; children: React.ReactNode; className?: string }) {
  return (
    <div className={cn("flex flex-col gap-0.5 px-2 py-1", className)}>
      {label && <div className="px-2 pt-2 pb-1 text-2xs font-medium text-fg-faint">{label}</div>}
      {children}
    </div>
  );
}

export function SidebarItem({
  icon,
  active,
  trailing,
  className,
  children,
  ...props
}: React.ComponentProps<"button"> & { icon?: React.ReactNode; active?: boolean; trailing?: React.ReactNode }) {
  return (
    <button
      type="button"
      className={cn(
        "flex h-7 w-full items-center gap-2 rounded-md px-2 text-left text-sm text-fg-muted transition-colors hover:bg-hover hover:text-fg [&_svg]:size-3.5 [&_svg]:shrink-0",
        active && "bg-active text-fg hover:bg-active",
        className,
      )}
      {...props}
    >
      {icon}
      <span className="flex-1 truncate">{children}</span>
      {trailing != null && <span className="text-2xs text-fg-faint tabular">{trailing}</span>}
    </button>
  );
}

export function SidebarSpacer() {
  return <div className="flex-1" />;
}

export function SidebarFooter({ children, className }: { children: React.ReactNode; className?: string }) {
  return <div className={cn("flex flex-col gap-2 border-t border-line p-2", className)}>{children}</div>;
}

export function ThemeSwitch({ className }: { className?: string }) {
  const { pref, setPref } = useTheme();
  return (
    <Segmented
      className={cn("w-full", className)}
      value={pref}
      onValueChange={setPref}
      options={[
        { value: "system", label: <Monitor aria-label="System theme" /> },
        { value: "dark", label: <Moon aria-label="Dark theme" /> },
        { value: "light", label: <Sun aria-label="Light theme" /> },
      ]}
    />
  );
}

/** 44px top bar of the content panel. */
export function PageHeader({
  title,
  description,
  actions,
  className,
}: {
  title: React.ReactNode;
  description?: React.ReactNode;
  actions?: React.ReactNode;
  className?: string;
}) {
  return (
    <header className={cn("flex h-11 shrink-0 items-center gap-3 border-b border-line px-4", className)}>
      <h1 className="truncate text-sm font-semibold">{title}</h1>
      {description && <span className="truncate text-xs text-fg-muted">{description}</span>}
      <div className="ml-auto flex shrink-0 items-center gap-2">{actions}</div>
    </header>
  );
}

/** Scrollable content area. Pass `flush` when the content is a full-bleed list/table. */
export function PageBody({ flush, className, children }: { flush?: boolean; className?: string; children: React.ReactNode }) {
  return <div className={cn("min-h-0 flex-1 overflow-y-auto", !flush && "p-4", className)}>{children}</div>;
}

/** Bottom status strip (totals, speeds, paths). */
export function StatusBar({ className, children }: { className?: string; children: React.ReactNode }) {
  return (
    <footer className={cn("flex h-7 shrink-0 items-center gap-3 border-t border-line px-4 text-xs text-fg-muted tabular", className)}>
      {children}
    </footer>
  );
}

/** Titled group of rows with a 1px outline. Use for settings and option groups. */
export function Section({
  title,
  description,
  actions,
  children,
  className,
}: {
  title?: React.ReactNode;
  description?: React.ReactNode;
  actions?: React.ReactNode;
  children: React.ReactNode;
  className?: string;
}) {
  return (
    <section className={cn("flex flex-col gap-2", className)}>
      {(title || actions) && (
        <div className="flex items-end justify-between gap-4">
          <div>
            {title && <h2 className="text-xs font-medium text-fg-muted">{title}</h2>}
            {description && <p className="text-xs text-fg-faint">{description}</p>}
          </div>
          {actions}
        </div>
      )}
      {children}
    </section>
  );
}

/** Bordered container; children are separated by hairlines. */
export function Card({ className, ...props }: React.ComponentProps<"div">) {
  return <div className={cn("divide-y divide-line rounded-lg border border-line bg-app/40 px-3", className)} {...props} />;
}

export function EmptyState({
  icon,
  title,
  description,
  action,
  className,
}: {
  icon?: React.ReactNode;
  title: string;
  description?: React.ReactNode;
  action?: React.ReactNode;
  className?: string;
}) {
  return (
    <div className={cn("flex h-full flex-col items-center justify-center gap-3 p-8 text-center", className)}>
      {icon && (
        <div className="flex size-8 items-center justify-center rounded-md border border-line text-fg-muted [&_svg]:size-4">
          {icon}
        </div>
      )}
      <div className="flex max-w-xs flex-col gap-1">
        <div className="text-sm font-medium">{title}</div>
        {description && <div className="text-xs text-fg-muted">{description}</div>}
      </div>
      {action}
    </div>
  );
}
