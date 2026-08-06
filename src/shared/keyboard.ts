export type HorizontalNavigationKey = "ArrowLeft" | "ArrowRight" | "Home" | "End";

export function nextHorizontalIndex(
  currentIndex: number,
  key: string,
  itemCount: number,
): number | null {
  if (itemCount <= 0) return null;
  switch (key as HorizontalNavigationKey) {
    case "ArrowLeft":
      return Math.max(0, currentIndex - 1);
    case "ArrowRight":
      return Math.min(itemCount - 1, currentIndex + 1);
    case "Home":
      return 0;
    case "End":
      return itemCount - 1;
    default:
      return null;
  }
}
