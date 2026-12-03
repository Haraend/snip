import { Fragment } from "react";
import { PageBody, PageHeader } from "@/components/shell";
import { Kbd } from "@/components/ui/misc";
import { GUIDE, type GuideBlock } from "@/lib/guide";

/** Text with `backticked` parts drawn as key caps. */
function Rich({ text }: { text: string }) {
  return (
    <>
      {text.split("`").map((part, i) =>
        // biome-ignore lint/suspicious/noArrayIndexKey: fixed text
        i % 2 ? <Kbd key={i} className="mx-0.5 align-middle">{part}</Kbd> : <Fragment key={i}>{part}</Fragment>,
      )}
    </>
  );
}

function Block({ block }: { block: GuideBlock }) {
  if (block.kind === "p") {
    return (
      <p className="text-sm leading-6 text-fg-muted">
        <Rich text={block.text} />
      </p>
    );
  }
  if (block.kind === "steps") {
    return (
      <ol className="flex flex-col gap-1">
        {block.items.map((item, i) => (
          // biome-ignore lint/suspicious/noArrayIndexKey: fixed text
          <li key={i} className="flex gap-3 text-sm leading-6 text-fg-muted">
            <span className="w-4 shrink-0 text-right text-fg-faint tabular">{i + 1}</span>
            <span className="min-w-0">
              <Rich text={item} />
            </span>
          </li>
        ))}
      </ol>
    );
  }
  return (
    <div className="divide-y divide-line rounded-lg border border-line px-3">
      {block.rows.map(([keys, action]) => (
        <div key={keys + action} className="flex min-h-8 items-center justify-between gap-4 py-1 text-sm">
          <span className="min-w-0 text-fg-muted">{action}</span>
          <span className="shrink-0">
            <Rich text={keys} />
          </span>
        </div>
      ))}
    </div>
  );
}

/** How to use the app: a list of sections on the left, the text on the right. */
export function GuidePage() {
  return (
    <>
      <PageHeader title="Guide" />
      <PageBody flush className="flex">
        <nav className="hidden w-56 shrink-0 flex-col gap-0.5 overflow-y-auto border-r border-line p-2 md:flex" aria-label="Sections">
          {GUIDE.map((s) => (
            <a key={s.id} href={`#guide-${s.id}`} className="flex h-7 items-center truncate rounded-md px-2 text-sm text-fg-muted hover:bg-hover hover:text-fg">
              {s.title}
            </a>
          ))}
        </nav>
        <div className="min-w-0 flex-1 overflow-y-auto p-4" data-selectable>
          <div className="mx-auto flex max-w-2xl flex-col gap-8 pb-8">
            {GUIDE.map((s) => (
              <section key={s.id} id={`guide-${s.id}`} className="flex scroll-mt-4 flex-col gap-3">
                <h2 className="text-base font-medium text-fg">{s.title}</h2>
                {s.blocks.map((b, i) => (
                  // biome-ignore lint/suspicious/noArrayIndexKey: fixed text
                  <Block key={i} block={b} />
                ))}
              </section>
            ))}
          </div>
        </div>
      </PageBody>
    </>
  );
}
