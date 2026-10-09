import { cx } from "../../shared/classNames";

/**
 * A path on one line that gives way in its middle (ADR-0175): its
 * directories shrink to an ellipsis before its last segment does, so a
 * narrow column still says which file it is. The whole path is its title,
 * and a selection copies all of it, since only the drawing is cut.
 */
export function PathText({ path, className }: { path: string; className?: string }) {
  const cut = Math.max(path.lastIndexOf("/"), path.lastIndexOf("\\"));
  // The separator stays with the name, so the cut reads "/priv…/name".
  const [head, tail] = cut > 0 && cut < path.length - 1
    ? [path.slice(0, cut), path.slice(cut)]
    : ["", path];
  return (
    <code className={cx("path-text", className)} title={path}>
      {head && <span className="path-text__head">{head}</span>}
      <span className="path-text__tail">{tail}</span>
    </code>
  );
}
