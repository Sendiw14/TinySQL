import anatomy from "@/content/anatomy.json";

const { heap, record } = anatomy;
const row = heap.slots[heap.slot];
const HEADER = 32;
const PAGE = 4096;

/** The real page that holds the row, drawn to scale. */
export function PageFigure() {
  const parts = [
    { color: "bg-ink", name: "Page header", range: `0 to ${HEADER}`, note: "type, page number, checksum" },
    {
      color: "bg-control",
      name: `${heap.slots.length} slots`,
      range: `${HEADER} to ${heap.freeStart}`,
      note: "4 bytes each: where a row starts and its length",
    },
    {
      color: "border border-control bg-surface",
      name: "Free space",
      range: `${heap.freeStart} to ${heap.freeEnd}`,
      note: "slots grow from the left, rows from the right",
    },
    {
      color: "border border-control bg-muted",
      name: "Rows",
      range: `${heap.freeEnd} to ${PAGE}`,
      note: `${heap.slots.length} rows, the oldest at the end`,
    },
    {
      color: "bg-accent",
      name: `Slot ${heap.slot}`,
      range: `${row?.offset} to ${(row?.offset ?? 0) + (row?.length ?? 0)}`,
      note: `the row with id 7, ${row?.length} bytes`,
    },
  ];
  return (
    <figure>
      <svg
        viewBox={`0 0 ${PAGE} 100`}
        preserveAspectRatio="none"
        className="h-16 w-full rounded-control border border-control bg-surface"
        role="img"
        aria-label={`Page ${heap.page} drawn to scale. The list below gives the same positions as text.`}
      >
        <rect width={HEADER} height="100" className="fill-ink" />
        {heap.slots.map((slot, i) => (
          <rect
            key={slot.offset}
            x={HEADER + i * 4}
            y="0"
            width="3"
            height="100"
            className={i === heap.slot ? "fill-accent" : "fill-control"}
          />
        ))}
        {heap.slots.map((slot, i) => (
          <rect
            key={slot.offset}
            x={slot.offset}
            y="0"
            width={slot.length}
            height="100"
            vectorEffect="non-scaling-stroke"
            className={i === heap.slot ? "fill-accent" : "fill-muted stroke-control"}
          />
        ))}
      </svg>
      <figcaption className="mt-4">
        <dl className="grid gap-x-8 gap-y-3 text-sm sm:grid-cols-2 lg:grid-cols-5">
          {parts.map((part) => (
            <div key={part.name}>
              <dt className="flex items-center gap-2 font-medium">
                <span aria-hidden="true" className={`size-3 ${part.color}`} />
                {part.name}
              </dt>
              <dd className="text-ink-2">
                <span className="font-mono">{part.range}</span>
                <br />
                {part.note}
              </dd>
            </div>
          ))}
        </dl>
      </figcaption>
    </figure>
  );
}

/** The real bytes of the row, field by field. */
export function RecordFigure() {
  const fields = [
    ["Row format", record.version, "1"],
    ["Columns", record.columns, "3"],
    ["NULL bits", record.nulls, "no NULL"],
    ["id", record.id, "7"],
    ["name length", record.nameLength, "5"],
    ["name", record.name, `'${anatomy.result}'`],
    ["year", record.year, "2026"],
  ] as const;
  return (
    <dl className="flex flex-wrap gap-2">
      {fields.map(([name, bytes, value]) => (
        <div
          key={name}
          className={`rounded-control border px-3 py-2 ${name === "name" ? "border-accent bg-muted" : "border-control bg-surface"}`}
        >
          <dt className="text-sm text-ink-2">{name}</dt>
          <dd>
            <span className="block font-mono text-sm break-words">{bytes}</span>
            <span className="block font-mono font-semibold">{value}</span>
          </dd>
        </div>
      ))}
    </dl>
  );
}

function Node({
  title,
  keys,
  note,
  strong,
}: {
  title: string;
  keys: string;
  note: string;
  strong?: boolean;
}) {
  return (
    <div
      className={`rounded-control border p-4 ${strong ? "border-accent bg-muted" : "border-control bg-surface"}`}
    >
      <p className="text-sm font-medium">{title}</p>
      <p className="font-mono text-lg font-semibold">{keys}</p>
      <p className="text-sm text-ink-2">{note}</p>
    </div>
  );
}

/** A tree the engine really built. `index` 0 is full, 1 is the same tree one insert later. */
export function TreeFigure({ index }: { index: 0 | 1 }) {
  const tree = anatomy.trees[index];
  if (!tree) return null;
  return (
    <div className="space-y-4">
      {tree.separators.length > 0 ? (
        <>
          <div className="mx-auto max-w-xs">
            <Node
              title="Root page"
              keys={tree.separators.join(", ")}
              note="Smaller keys go left, the rest right"
              strong
            />
          </div>
          <svg viewBox="0 0 100 10" preserveAspectRatio="none" aria-hidden="true" className="h-8 w-full">
            <path
              d="M50 0 25 10M50 0 75 10"
              vectorEffect="non-scaling-stroke"
              className="fill-none stroke-control"
              strokeWidth="1.5"
            />
          </svg>
        </>
      ) : null}
      <div className={`grid grid-cols-1 gap-4 ${tree.leaves.length > 1 ? "sm:grid-cols-2" : ""}`}>
        {tree.leaves.map((leaf) => (
          <Node
            key={leaf.first}
            title={tree.leaves.length > 1 ? "Leaf page" : "Root page, also the only leaf"}
            keys={`${leaf.first} to ${leaf.last}`}
            note={`${leaf.entries} keys, each with the page and slot of its row`}
          />
        ))}
      </div>
    </div>
  );
}
