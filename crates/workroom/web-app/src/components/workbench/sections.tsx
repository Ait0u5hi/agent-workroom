// @wb-kit name=wb-sections title="Marketing sections" deps=lucide-react ui=button,tabs kit=wb-log
import { useId, useState, type ComponentType, type ReactNode } from "react";
import { ArrowRight, Check, Menu } from "lucide-react";
import { Button, buttonVariants } from "@/components/ui/button";
import { Tabs, TabsList, TabsTrigger } from "@/components/ui/tabs";
import { cn } from "@/lib/utils";
import { logAction } from "./log";

/*
 * The sections every marketing page is made of (Preline's and Tailwind Plus's marketing families, shadcnblocks):
 * header, hero, proof, section heading, features, steps, pricing, quotes, FAQ, closing ask, footer. Each takes data
 * and no copy of its own, so a page is its data file plus a list of sections. Every action and link is logged
 * (`cta.click`, `nav.open`, `pricing.period`, `faq.open`, `footer.open`); an action with an `href` is a link, one
 * without is a button. The phone menu is a native popover, the FAQ native `<details>`, the hero's product picture
 * inert (a picture of the product, not a second copy of its controls). Look comes from the system: type set tight,
 * one accent for the one action, cards that separate by fill.
 */

/** A call to action: a link when it has `href`, a button otherwise. `name` is what the log calls it. */
export type SectionAction = { label: ReactNode; href?: string; name?: string; onClick?: () => void };
export type SectionLink = { id: string; label: string; href?: string };
type Icon = ComponentType<{ className?: string; "aria-hidden"?: boolean }>;

function Act({ action, variant = "default", size = "lg", className, arrow }: {
  action: SectionAction; variant?: "default" | "outline" | "ghost"; size?: "default" | "lg"; className?: string; arrow?: boolean;
}) {
  const name = action.name ?? (typeof action.label === "string" ? action.label : "action");
  const run = () => { logAction("cta.click", { name }); action.onClick?.(); };
  // Labels wrap instead of spilling out of the pill: a long translation must not push the page sideways.
  const cls = cn("wb-press h-auto max-w-full whitespace-normal rounded-full py-1.5", size === "lg" ? "min-h-12 px-6 text-base" : "min-h-8", className);
  const inner = <>{action.label}{arrow && <ArrowRight className="size-4" aria-hidden />}</>;
  return action.href
    ? <a href={action.href} onClick={run} className={cn(buttonVariants({ variant, size }), cls)}>{inner}</a>
    : <Button type="button" variant={variant} size={size} onClick={run} className={cls}>{inner}</Button>;
}

const linkTo = (l: SectionLink) => l.href ?? `#/${l.id}`;
const ring = "focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring";

export function SiteHeader({ brand, logo, nav = [], primary, signIn, extras, className }: {
  brand: ReactNode; logo?: ReactNode; nav?: SectionLink[]; primary?: SectionAction; signIn?: SectionAction;
  /** Beside the actions on wide screens and at the foot of the phone menu: a theme toggle, a language picker. */
  extras?: ReactNode; className?: string;
}) {
  const menu = `menu-${useId().replace(/[^a-zA-Z0-9]/g, "")}`;
  return (
    <header className={cn("sticky top-0 z-30 border-b bg-background/85 backdrop-blur supports-[backdrop-filter]:bg-background/70", className)}>
      <div className="mx-auto flex h-16 max-w-6xl items-center gap-6 px-4 md:px-6">
        <a href="#/" className={cn("flex min-w-0 items-center gap-2 rounded-md font-display text-lg font-bold tracking-tight", ring)} onClick={() => logAction("nav.home")}>
          {logo}<span className="truncate">{brand}</span>
        </a>
        {nav.length > 0 && (
          <nav aria-label="Main" className="hidden items-center gap-1 md:flex">
            {nav.map((l) => (
              <a key={l.id} href={linkTo(l)} onClick={() => logAction("nav.open", { id: l.id })}
                className={cn("rounded-md px-3 py-2 text-sm text-muted-foreground transition-colors hover:text-foreground", ring)}>{l.label}</a>
            ))}
          </nav>
        )}
        <div className="ml-auto flex items-center gap-3">
          {extras && <span className="hidden sm:block">{extras}</span>}
          {signIn && <span className="hidden sm:block"><Act action={signIn} variant="ghost" size="default" /></span>}
          {primary && <span className="hidden sm:block"><Act action={primary} size="default" className="min-h-9 px-4" /></span>}
          {(nav.length > 0 || primary || extras) && (
            <button type="button" popoverTarget={menu} aria-label="Open menu" onClick={() => logAction("nav.menu")}
              className={cn("grid size-10 place-items-center rounded-md hover:bg-muted md:hidden", ring)}>
              <Menu className="size-5" aria-hidden />
            </button>
          )}
        </div>
      </div>
      <div id={menu} popover="auto" className="wb-float m-0 ml-auto mr-3 mt-16 w-64 rounded-2xl bg-card p-2 text-foreground">
        <nav aria-label="Menu" className="flex flex-col">
          {nav.map((l) => (
            <a key={l.id} href={linkTo(l)} className="rounded-lg px-3 py-2.5 text-sm hover:bg-muted"
              onClick={() => { logAction("nav.open", { id: l.id }); document.getElementById(menu)?.hidePopover(); }}>{l.label}</a>
          ))}
          {signIn && <Act action={signIn} variant="ghost" size="default" className="mt-1 justify-start px-3" />}
          {extras && <div className="mt-1 flex items-center justify-between border-t px-3 pt-3">{extras}</div>}
          {primary && <Act action={primary} size="default" className="mt-3 min-h-10" />}
        </nav>
      </div>
    </header>
  );
}

export function Hero({ eyebrow, title, body, primary, secondary, picture, pictureLabel, className }: {
  /** A short line above the title that links somewhere ("New: approvals from your phone"). */
  eyebrow?: SectionLink;
  title: ReactNode; body?: ReactNode; primary?: SectionAction; secondary?: SectionAction;
  /** The product itself, drawn from kit parts with sample data; shown inert under the actions. */
  picture?: ReactNode;
  /** Names the picture ("Tidewater cockpit, with sample data"). */
  pictureLabel?: string; className?: string;
}) {
  return (
    <section className={cn("mx-auto max-w-6xl px-4 pb-16 pt-14 md:px-6 md:pt-24", className)}>
      <div className="mx-auto max-w-3xl text-center">
        {eyebrow && (
          <a href={linkTo(eyebrow)} onClick={() => logAction("hero.eyebrow", { id: eyebrow.id })}
            className={cn("inline-flex max-w-full items-center gap-2 rounded-full bg-card px-3 py-1 text-sm ring-1 ring-border hover:ring-primary/50", ring)}>
            <span className="wb-live size-1.5 shrink-0 rounded-full bg-primary" aria-hidden /> <span className="min-w-0">{eyebrow.label}</span> <ArrowRight className="size-3.5 shrink-0" aria-hidden />
          </a>
        )}
        <h1 className="text-balance mt-6 font-display text-4xl font-bold tracking-tight sm:text-5xl md:text-6xl">{title}</h1>
        {body && <p className="mx-auto mt-5 max-w-xl text-pretty text-lg text-muted-foreground">{body}</p>}
        {(primary || secondary) && (
          <div className="mt-8 flex flex-col justify-center gap-3 sm:flex-row">
            {primary && <Act action={primary} arrow className="wb-glow" />}
            {secondary && <Act action={secondary} variant="outline" />}
          </div>
        )}
      </div>
      {picture && (
        <figure className="wb-float mx-auto mt-14 max-w-5xl overflow-hidden rounded-3xl bg-muted/60 p-2 md:p-3" aria-label={pictureLabel}>
          <div className="space-y-4 rounded-2xl bg-background p-3 md:p-5" inert>{picture}</div>
        </figure>
      )}
    </section>
  );
}

export function ProofBand({ label, names = [], metrics = [], className }: {
  /** Over the names: "Teams running agents in production". */
  label?: ReactNode; names?: string[]; metrics?: { value: ReactNode; label: string }[]; className?: string;
}) {
  return (
    <section aria-label="Who uses it" className={cn("border-y bg-card/50", className)}>
      <div className="mx-auto grid max-w-6xl gap-10 px-4 py-12 md:grid-cols-[1fr_1.2fr] md:px-6">
        <div>
          {label && <p className="text-sm text-muted-foreground">{label}</p>}
          <ul className="mt-4 flex flex-wrap gap-x-6 gap-y-2 font-display text-lg font-semibold tracking-tight text-muted-foreground">
            {names.map((n) => <li key={n}>{n}</li>)}
          </ul>
        </div>
        {metrics.length > 0 && (
          <dl className="grid grid-cols-[repeat(auto-fit,minmax(6.5rem,1fr))] gap-4">
            {metrics.map((m) => (
              <div key={m.label} className="flex flex-col-reverse">
                <dt className="mt-1 text-sm text-muted-foreground">{m.label}</dt>
                <dd className="wb-num font-display text-3xl font-bold tracking-tight md:text-4xl">{m.value}</dd>
              </div>
            ))}
          </dl>
        )}
      </div>
    </section>
  );
}

export function SectionHead({ id, kicker, title, body, className }: {
  /** The anchor the header's links scroll to. */
  id?: string; kicker?: ReactNode; title: ReactNode; body?: ReactNode; className?: string;
}) {
  return (
    <div id={id} className={cn("mx-auto max-w-2xl scroll-mt-24 text-center", className)}>
      {kicker && <p className="text-sm font-medium text-muted-foreground">{kicker}</p>}
      <h2 className="text-balance mt-2 font-display text-3xl font-bold tracking-tight md:text-4xl">{title}</h2>
      {body && <p className="mt-4 text-pretty text-muted-foreground">{body}</p>}
    </div>
  );
}

type Head = { id?: string; kicker?: ReactNode; title: ReactNode; body?: ReactNode; className?: string };

export function FeatureGrid({ features, ...head }: Head & { features: { icon?: Icon; title: string; body: ReactNode }[] }) {
  return (
    <section className={cn("mx-auto max-w-6xl px-4 py-20 md:px-6", head.className)}>
      <SectionHead {...head} className={undefined} />
      <ul className="mt-12 grid gap-4 sm:grid-cols-2 lg:grid-cols-3">
        {features.map(({ icon: I, title, body }) => (
          <li key={title} className="min-w-0 break-words rounded-2xl bg-card p-6">
            {I && <span className="grid size-10 place-items-center rounded-xl bg-primary/10 text-primary"><I className="size-5" aria-hidden /></span>}
            <h3 className={cn("text-balance font-display text-lg font-semibold tracking-tight", I && "mt-4")}>{title}</h3>
            <p className="mt-2 text-sm leading-6 text-muted-foreground">{body}</p>
          </li>
        ))}
      </ul>
    </section>
  );
}

export function StepList({ steps, ...head }: Head & { steps: { title: string; body: ReactNode }[] }) {
  return (
    <section className={cn("bg-card/50 py-20", head.className)}>
      <div className="mx-auto max-w-6xl px-4 md:px-6">
        <SectionHead {...head} className={undefined} />
        <ol className="mt-12 grid gap-8 md:grid-cols-3">
          {steps.map((s, i) => (
            <li key={s.title} className="min-w-0 break-words">
              <span className="wb-num font-mono text-sm text-muted-foreground" aria-hidden>{String(i + 1).padStart(2, "0")}</span>
              <h3 className="text-balance mt-2 font-display text-xl font-semibold tracking-tight">{s.title}</h3>
              <p className="mt-2 text-muted-foreground">{s.body}</p>
            </li>
          ))}
        </ol>
      </div>
    </section>
  );
}

export type Tier = {
  name: string; blurb?: ReactNode;
  /** Price per period id ("month", "year"); 0 says "Free". */
  price: Record<string, number>;
  features: string[]; cta: SectionAction;
  /** The tier to steer to: ringed, its action filled, and named by `badge` in words. */
  featured?: boolean; badge?: string;
};

export function PricingTable({ tiers, periods = [{ id: "month", label: "Monthly" }, { id: "year", label: "Yearly" }],
  defaultPeriod, currency = "€", unit = "/ seat a month", ...head }: Head & {
  tiers: Tier[]; periods?: { id: string; label: string }[]; defaultPeriod?: string; currency?: string;
  /** After a price: "/ seat a month". */
  unit?: string;
}) {
  const [period, setPeriod] = useState(defaultPeriod ?? periods.at(-1)?.id ?? "month");
  return (
    <section className={cn("mx-auto max-w-6xl px-4 py-20 md:px-6", head.className)}>
      <SectionHead {...head} className={undefined} />
      {periods.length > 1 && (
        <div className="mt-8 flex justify-center">
          <Tabs value={period} onValueChange={(v) => { logAction("pricing.period", { period: v }); setPeriod(String(v)); }}>
            <TabsList className="h-auto max-w-full flex-wrap rounded-full">
              {periods.map((p) => <TabsTrigger key={p.id} value={p.id} className="h-auto min-h-7 rounded-full px-4 whitespace-normal sm:whitespace-nowrap">{p.label}</TabsTrigger>)}
            </TabsList>
          </Tabs>
        </div>
      )}
      <ul className="mt-10 grid gap-4 lg:grid-cols-3">
        {tiers.map((t) => {
          const p = t.price[period] ?? 0;
          return (
            <li key={t.name} className={cn("flex min-w-0 flex-col break-words rounded-2xl bg-card p-6", t.featured && "wb-lift ring-2 ring-primary")}>
              <div className="flex flex-wrap items-center justify-between gap-2">
                <h3 className="text-balance font-display text-lg font-semibold tracking-tight">{t.name}</h3>
                {t.featured && t.badge && <span className="rounded-full bg-primary px-2.5 py-0.5 text-xs font-medium text-primary-foreground">{t.badge}</span>}
              </div>
              {t.blurb && <p className="mt-1 text-sm text-muted-foreground">{t.blurb}</p>}
              <p className="mt-6 flex flex-wrap items-baseline gap-1">
                <span className="wb-num min-w-0 max-w-full break-all font-display text-4xl font-bold tracking-tight">{p ? `${currency}${p}` : "Free"}</span>
                {p > 0 && <span className="text-sm text-muted-foreground">{unit}</span>}
              </p>
              <ul className="mt-6 flex-1 space-y-2.5 text-sm">
                {t.features.map((f) => <li key={f} className="flex min-w-0 gap-2"><Check className="mt-0.5 size-4 shrink-0 text-primary" aria-hidden />{f}</li>)}
              </ul>
              <Act action={{ name: `tier-${t.name.toLowerCase()}`, ...t.cta }} variant={t.featured ? "default" : "outline"} size="default" className="mt-8 min-h-11" />
            </li>
          );
        })}
      </ul>
    </section>
  );
}

export function Quotes({ quotes, label = "What people say", className }: {
  quotes: { quote: ReactNode; name: string; role?: string }[]; label?: string; className?: string;
}) {
  return (
    <section aria-label={label} className={cn("mx-auto grid max-w-6xl gap-4 px-4 pb-20 md:grid-cols-2 md:px-6", className)}>
      {quotes.map((q) => (
        <figure key={q.name} className="min-w-0 break-words rounded-2xl bg-card p-6 md:p-8">
          <blockquote className="text-pretty font-display text-xl leading-snug tracking-tight">“{q.quote}”</blockquote>
          <figcaption className="mt-5 text-sm"><span className="font-semibold">{q.name}</span>{q.role && <span className="text-muted-foreground"> · {q.role}</span>}</figcaption>
        </figure>
      ))}
    </section>
  );
}

export function Faq({ items, ...head }: Head & { items: { q: string; a: ReactNode }[] }) {
  return (
    <section className={cn("mx-auto max-w-3xl px-4 pb-20 md:px-6", head.className)}>
      <SectionHead {...head} className={undefined} />
      <div className="mt-10 divide-y rounded-2xl bg-card">
        {items.map((f) => (
          <details key={f.q} className="group px-5 py-4" onToggle={(e) => (e.currentTarget as HTMLDetailsElement).open && logAction("faq.open", { q: f.q })}>
            <summary className={cn("flex min-h-6 cursor-pointer list-none items-center justify-between gap-4 rounded-md font-medium [&::-webkit-details-marker]:hidden", ring)}>
              {f.q}<span className="text-xl leading-none text-muted-foreground transition-transform group-open:rotate-45 motion-reduce:transition-none" aria-hidden>+</span>
            </summary>
            <p className="mt-3 text-muted-foreground">{f.a}</p>
          </details>
        ))}
      </div>
    </section>
  );
}

export function CtaBand({ title, body, primary, secondary, className }: {
  title: ReactNode; body?: ReactNode; primary: SectionAction; secondary?: SectionAction; className?: string;
}) {
  return (
    <section className={cn("mx-auto max-w-6xl px-4 pb-20 md:px-6", className)}>
      <div className="wb-wash rounded-3xl bg-card px-6 py-14 text-center md:py-20">
        <h2 className="text-balance mx-auto max-w-2xl font-display text-3xl font-bold tracking-tight md:text-4xl">{title}</h2>
        {body && <p className="mx-auto mt-4 max-w-md text-pretty text-muted-foreground">{body}</p>}
        <div className="mt-8 flex flex-col justify-center gap-3 sm:flex-row">
          <Act action={primary} arrow className="wb-glow" />
          {secondary && <Act action={secondary} variant="outline" />}
        </div>
      </div>
    </section>
  );
}

export function SiteFooter({ brand, blurb, columns = [], note, className }: {
  brand: ReactNode; blurb?: ReactNode; columns?: { title: string; links: SectionLink[] }[];
  /** The last line: "© 2026 Tidewater". */
  note?: ReactNode; className?: string;
}) {
  return (
    <footer className={cn("border-t", className)}>
      <div className="mx-auto grid max-w-6xl gap-8 px-4 py-12 sm:grid-cols-2 md:grid-cols-[1.5fr_repeat(3,1fr)] md:px-6">
        <div>
          <p className="font-display text-lg font-bold tracking-tight">{brand}</p>
          {blurb && <p className="mt-2 max-w-xs text-sm text-muted-foreground">{blurb}</p>}
        </div>
        {columns.map((c) => (
          <nav key={c.title} aria-label={c.title}>
            <p className="text-sm font-semibold">{c.title}</p>
            <ul className="mt-3 space-y-1 text-sm text-muted-foreground">
              {c.links.map((l) => (
                <li key={l.id}><a href={linkTo(l)} onClick={() => logAction("footer.open", { link: l.id })} className={cn("inline-block rounded-sm py-1 hover:text-foreground", ring)}>{l.label}</a></li>
              ))}
            </ul>
          </nav>
        ))}
      </div>
      {note && <p className="mx-auto max-w-6xl px-4 pb-10 text-xs text-muted-foreground md:px-6">{note}</p>}
    </footer>
  );
}
