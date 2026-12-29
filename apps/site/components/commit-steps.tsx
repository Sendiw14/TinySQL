import anatomy from "@/content/anatomy.json";
import { Stepper } from "./stepper";

const { bytes, images, sql } = anatomy.commit;
const total = bytes.header + bytes.begin + bytes.image * images.length + bytes.commit;
const number = (n: number) => n.toLocaleString("en");

type Row = { log: string; database: string; crash: string };

function Body({ text, row }: { text: string; row: Row }) {
  return (
    <div className="grid gap-6 lg:grid-cols-[3fr_4fr]">
      <p className="max-w-[60ch] text-lg">{text}</p>
      <dl className="divide-y divide-hairline rounded-control border border-control bg-surface text-sm">
        {[
          ["Log file", row.log],
          ["Database file", row.database],
          ["If the program stops here", row.crash],
        ].map(([name, value]) => (
          <div key={name} className="grid gap-1 p-4 sm:grid-cols-[11rem_1fr]">
            <dt className="text-ink-2">{name}</dt>
            <dd className="font-medium">{value}</dd>
          </div>
        ))}
      </dl>
    </div>
  );
}

const steps = [
  {
    name: "Write the pages to a log",
    text: `This insert changes ${images.length} pages: ${images.map((i) => i.kind).join(", ")}. Whole copies of them go to a second file, the write-ahead log. The database file is not touched.`,
    row: {
      log: `Header and ${images.length} page copies, synced`,
      database: "Old state",
      crash: "The row is not there. The change never happened.",
    },
  },
  {
    name: "Write the commit record",
    text: `A last record of ${bytes.commit} bytes says that the change is complete. Then the engine asks the system to put it on the disk and waits. When that call succeeds, the change is saved.`,
    row: {
      log: `Complete, ${number(total)} bytes`,
      database: "Old state",
      crash: "Before the sync succeeds: either state, and the engine says so. After it: the row is there.",
    },
  },
  {
    name: "Copy to the database",
    text: "Now the pages are copied to their places in the database file, the first page of the file last. A crash in the middle can leave a half-written page. The log still has a good copy of each one.",
    row: {
      log: "Complete",
      database: "Old and new pages mixed, until the sync",
      crash: "The next open copies all pages from the log again. The row is there.",
    },
  },
  {
    name: "Empty the log",
    text: "The database file is synced, so the log has done its job. It is cut to zero bytes and the next change starts a new one.",
    row: { log: "Empty", database: "New state", crash: "Nothing to repair. The row is there." },
  },
];

export function CommitSteps() {
  return (
    <div className="space-y-6">
      <pre className="overflow-x-auto font-mono text-sm break-words whitespace-pre-wrap">{sql}</pre>
      <Stepper
        label="One commit, step by step"
        steps={steps.map(({ name, text, row }) => ({ name, body: <Body text={text} row={row} /> }))}
      />
    </div>
  );
}
