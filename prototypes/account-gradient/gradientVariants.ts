// PROTOTYPE / THROWAWAY. The five arrangements this spike compares. Each is a
// pure function over the card descriptors — no wrapper elements, no CSS
// `order` — because both would break something the shell guarantees.

import { coverageHasEvidence } from "../../src/components/primitives/accountEvidence";
import { bodyKindDepth, type GradientCard } from "./gradientPages";
import type { EvidenceRank } from "../../src/components/primitives/structureEvidence";

export type VariantKey = "A" | "B" | "C" | "D" | "E";

export interface ArrangedCard extends GradientCard {
  /** Extra classes on the article. `AccountCard` forwards `className` verbatim. */
  className: string;
  /** Takes the whole grid row. */
  wide: boolean;
  /** Gets the taller band, and tells a collection body to size for it. */
  leadBand: boolean;
}

export interface VariantDescriptor {
  key: VariantKey;
  name: string;
  stance: string;
  /** What a reader should watch for when this variant is on screen. */
  watch: string;
}

export const VARIANTS: readonly VariantDescriptor[] = [
  {
    key: "A",
    name: "现状 baseline",
    stance: "生产今天的样子，对照组",
    watch: "把窗口拉宽：四张卡排成一行，重要度梯度整个消失。拉窄到一列它才回来。",
  },
  {
    key: "B",
    name: "rank 阶梯",
    stance: "卡片声明 lead / support / trace，按 rank 分三层",
    watch: "梯度与窗口宽度无关了。注意 lead 只给宽度不给高度 —— 撑高 facts 卡只会得到一片空白。代价是 103 张卡片都要有人判一次 rank。",
  },
  {
    key: "C",
    name: "详情扶梯",
    stance: "按 body kind 自动排序，密度逐层递增",
    watch: "零编辑成本，但最深的 collection 也是最高的 —— 密度递增和高度递增互相打架。",
  },
  {
    key: "D",
    name: "主账目 + 平架",
    stance: "首位卡片占整行并拿到加宽band，其余保持对等",
    watch: "复用已有的 wide 机制。主账目选的是「这一页存在的理由」——Row Group 页是 Column chunks，Overview 页是 Format。注意此时最详细的账目跑到了最上面：重要度递减和细节递增在这里是反向的。",
  },
  {
    key: "E",
    name: "纯理由卡自动降级",
    stance: "只做零成本那一条：reason-only 卡片降成底部单行",
    watch: "没人需要判断，coverage kind 自己说了算。看底部那条 Bloom coverage。",
  },
];

const RANK_ORDER: Record<EvidenceRank, number> = { lead: 0, support: 1, trace: 2 };

/**
 * A card that states a reason instead of an account.
 *
 * `coverageHasEvidence` alone is false for SEVEN kinds — the six reason-only
 * ones plus `pending` — and demoting `pending` would fling a hydrating page's
 * sections to the bottom and back, which ADR-0075 explicitly forbids. The
 * `pending` exclusion is the whole difference between a sound derivation and a
 * visible hydration bug.
 */
export function isReasonOnly(card: GradientCard): boolean {
  return !coverageHasEvidence(card.coverage) && card.coverage.kind !== "pending";
}

/** A body that scrolls inside its own track, and so can spend a taller band. */
function wantsHeight(kind: GradientCard["bodyKind"]): boolean {
  return kind === "collection" || kind === "bytes" || kind === "raw";
}

/**
 * The account a route exists to show.
 *
 * A bounded collection wins when there is one: a Row Group page is opened to
 * reach its Column Chunks, and the facts above them are context. Falling back
 * to the first `lead`-ranked card covers the pages whose whole evidence is
 * facts — an Overview has no collection, and its Format account leads.
 *
 * This is also where the two axes visibly disagree. Importance-decreasing wants
 * the collection first; detail-increasing wants it last. A page whose reason
 * for existing IS its most detailed account cannot satisfy both.
 */
function leadOf(cards: GradientCard[]): GradientCard | undefined {
  return (
    cards.find((card) => wantsHeight(card.bodyKind) && !isReasonOnly(card))
    ?? cards.find((card) => card.rank === "lead")
    ?? cards[0]
  );
}

function plain(card: GradientCard): ArrangedCard {
  return { ...card, className: "", wide: false, leadBand: false };
}

/** Array.prototype.sort is stable, so equal keys keep their authored order. */
function sortBy(cards: GradientCard[], key: (card: GradientCard) => number): GradientCard[] {
  return [...cards].sort((a, b) => key(a) - key(b));
}

export function arrange(variant: VariantKey, cards: GradientCard[]): ArrangedCard[] {
  switch (variant) {
    case "A":
      return cards.map(plain);

    case "B": {
      // Bands are expressed as sort order plus a class, never as wrapper divs:
      // every promotion rule in account-grid.css is a strict
      // `.account-page > .account-page__grid > .account-card` chain, so one
      // intervening element silently switches the whole height contract off.
      return sortBy(cards, (card) => RANK_ORDER[card.rank]).map((card) => ({
        ...card,
        className: `is-rank-${card.rank}`,
        wide: card.rank !== "support",
        leadBand: card.rank === "lead",
      }));
    }

    case "C": {
      // Sorting the descriptors rather than setting CSS `order` is the point:
      // `order` would desync visual position from DOM and tab order, and the
      // shell's own doc comment claims reading order as the thing it owns.
      return sortBy(cards, (card) => bodyKindDepth(card.bodyKind)).map((card) => {
        const depth = bodyKindDepth(card.bodyKind);
        return {
          ...card,
          className: `is-body-${card.bodyKind}`,
          wide: depth >= bodyKindDepth("collection"),
          leadBand: false,
        };
      });
    }

    case "D": {
      // Width already generalises for free — `.account-card.is-wide` is not
      // gated on `:only-child`. Only the height half is, which is why the lead
      // gets a fixed band through the body context rather than the pane.
      const lead = leadOf(cards);
      if (!lead) return cards.map(plain);
      return [
        {
          ...lead,
          className: "is-lead",
          wide: true,
          // Promoting a ledger of facts buys nothing: given a taller track it
          // becomes a full-width box of whitespace. Only a body that scrolls
          // inside its track can spend the band.
          leadBand: wantsHeight(lead.bodyKind),
        },
        ...cards.filter((card) => card.id !== lead.id).map(plain),
      ];
    }

    case "E": {
      const evidence = cards.filter((card) => !isReasonOnly(card));
      const reasons = cards.filter(isReasonOnly);
      return [
        ...evidence.map(plain),
        ...reasons.map((card) => ({
          ...card,
          className: "is-reason-only",
          // Its own selector, never `is-wide`: that class means "this account
          // IS the page" and carries height promotions a refusal must not get.
          wide: false,
          leadBand: false,
        })),
      ];
    }
  }
}
