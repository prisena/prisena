import { cx } from "../../shared/classNames";

/**
 * Words on one line that give way in their middle (ADR-0175): the `head`
 * shrinks to an ellipsis before the `tail` does, so a narrow column still
 * says the most specific part — a path's file name, a trail's last level.
 * The whole is its title, and a selection copies all of it, since only the
 * drawing is cut.
 */
export function MiddleCutText({ head, tail, title, className }: {
  head: string;
  tail: string;
  title: string;
  className?: string;
}) {
  return (
    <code className={cx("path-text", className)} title={title}>
      {head && <span className="path-text__head">{head}</span>}
      <span className="path-text__tail">{tail}</span>
    </code>
  );
}

/** A path cut in its middle, its last segment (with its separator) kept whole. */
export function PathText({ path, className }: { path: string; className?: string }) {
  const cut = Math.max(path.lastIndexOf("/"), path.lastIndexOf("\\"));
  // The separator stays with the name, so the cut reads "/priv…/name".
  const [head, tail] = cut > 0 && cut < path.length - 1
    ? [path.slice(0, cut), path.slice(cut)]
    : ["", path];
  return <MiddleCutText head={head} tail={tail} title={path} {...(className === undefined ? {} : { className })} />;
}
