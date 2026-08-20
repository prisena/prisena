/** A route section's heading, shared by every format's structure views. */
export function SectionTitle({ title, subtitle }: { title: string; subtitle?: string }) {
  return <div className="section-title"><h3>{title}</h3>{subtitle && <span>{subtitle}</span>}</div>;
}
