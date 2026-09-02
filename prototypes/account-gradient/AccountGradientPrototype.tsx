/// <reference types="vite/client" />

// PROTOTYPE / THROWAWAY. Does a middle page's importance actually decrease as
// the reader goes down it? Five arrangements of the same two Parquet pages,
// switchable through ?variant=A|B|C|D|E. Browser Mock only: no native bridge,
// decoder, source, or remote request.

import { useCallback, useEffect, useState } from "react";
import { PrototypeSwitcher, type PrototypeVariant } from "../PrototypeSwitcher";
import { AccountCard } from "../../src/components/primitives/AccountCard";
import {
  AccountBoundary,
  AccountGridPage,
} from "../../src/components/primitives/AccountGridPage";
import { useOverviewPage, useRowGroupPage } from "./gradientPages";
import { arrange, VARIANTS, type VariantKey } from "./gradientVariants";

type RouteKey = "overview" | "row-group";

const ROUTES: ReadonlyArray<{ key: RouteKey; label: string; note: string }> = [
  {
    key: "overview",
    label: "Parquet Overview",
    note: "四条带齐全：身份 + 4 个读数 + 4 张 facts 卡 + boundary",
  },
  {
    key: "row-group",
    label: "Parquet Row Group",
    note: "生产没有 claims 带也没有 boundary，头条读数埋在卡片体里",
  },
];

const isDevelopment = import.meta.env.DEV;

function readVariant(): VariantKey {
  const value = new URLSearchParams(window.location.search).get("variant")?.toUpperCase();
  return value === "B" || value === "C" || value === "D" || value === "E" ? value : "A";
}

export function AccountGradientPrototype() {
  const [variant, setVariant] = useState<VariantKey>(readVariant);
  const [route, setRoute] = useState<RouteKey>("row-group");
  const [liftClaims, setLiftClaims] = useState(false);

  const selectVariant = useCallback((next: VariantKey) => {
    const url = new URL(window.location.href);
    url.searchParams.set("variant", next);
    window.history.replaceState(null, "", url);
    setVariant(next);
  }, []);

  const cycleVariant = useCallback(
    (offset: number) => {
      const index = VARIANTS.findIndex((item) => item.key === variant);
      const next = VARIANTS[(index + offset + VARIANTS.length) % VARIANTS.length];
      selectVariant(next.key);
    },
    [selectVariant, variant],
  );

  useEffect(() => {
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.key !== "ArrowLeft" && event.key !== "ArrowRight") return;
      const target = event.target as HTMLElement | null;
      if (
        target?.closest(
          "input, textarea, select, button, [contenteditable='true'], [role='tab'], [role='treeitem'], [role='separator']",
        )
      ) {
        return;
      }
      event.preventDefault();
      cycleVariant(event.key === "ArrowRight" ? 1 : -1);
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [cycleVariant]);

  useEffect(() => {
    const onPopState = () => setVariant(readVariant());
    window.addEventListener("popstate", onPopState);
    return () => window.removeEventListener("popstate", onPopState);
  }, []);

  const overviewPage = useOverviewPage();
  const rowGroupPage = useRowGroupPage(liftClaims);
  const page = route === "overview" ? overviewPage : rowGroupPage;
  const arranged = arrange(variant, page.cards);

  const current = VARIANTS.find((item) => item.key === variant) ?? VARIANTS[0];
  const currentRoute = ROUTES.find((item) => item.key === route) ?? ROUTES[0];
  const switcherVariant: PrototypeVariant<VariantKey> = {
    key: current.key,
    name: current.name,
    stance: current.stance,
  };

  return (
    <div className="prototype-root agp-prototype-root" data-variant={variant}>
      <header className="agp-chrome">
        <div className="agp-mock-banner" role="note">
          <strong>PROTOTYPE · BROWSER MOCK</strong>
          <span>静态内存 fixture，不调用任何原生命令、解码器或数据源</span>
        </div>

        <div className="agp-controls">
          <div className="agp-segmented" role="group" aria-label="Route">
            {ROUTES.map((item) => (
              <button
                key={item.key}
                type="button"
                className={item.key === route ? "is-active" : ""}
                aria-pressed={item.key === route}
                onClick={() => setRoute(item.key)}
              >
                {item.label}
              </button>
            ))}
          </div>

          <label className="agp-toggle">
            <input
              type="checkbox"
              checked={liftClaims}
              disabled={route !== "row-group"}
              onChange={(event) => setLiftClaims(event.target.checked)}
            />
            <span>补上 claims 带（把埋在卡片体里的 4 个读数提到主要 Metric 层）</span>
          </label>
        </div>

        <p className="agp-watch">
          <strong>{current.key} · {current.name}</strong>
          <span>{current.watch}</span>
          <em>{currentRoute.note}</em>
        </p>
      </header>

      <div className="agp-pane">
        <div className="session-page-scroll">
          <div className="session-page-content">
            <AccountGridPage
              identity={page.identity}
              claims={page.claims}
              boundary={
                page.boundaryScope ? (
                  <AccountBoundary
                    scope={page.boundaryScope}
                    warnings={page.boundaryWarnings ?? []}
                  />
                ) : undefined
              }
            >
              {arranged.map((card) => (
                <AccountCard
                  key={card.id}
                  id={card.id}
                  icon={card.icon}
                  tone={card.tone}
                  title={card.title}
                  bodyKind={card.bodyKind}
                  question={card.question}
                  coverage={card.coverage}
                  provenance={card.provenance}
                  wide={card.wide}
                  className={card.className}
                >
                  {card.body?.({ leadBand: card.leadBand })}
                </AccountCard>
              ))}
            </AccountGridPage>
          </div>
        </div>
      </div>

      {isDevelopment && (
        <PrototypeSwitcher
          current={switcherVariant}
          onPrevious={() => cycleVariant(-1)}
          onNext={() => cycleVariant(1)}
          className="agp-switcher prototype-switcher"
        />
      )}
    </div>
  );
}
