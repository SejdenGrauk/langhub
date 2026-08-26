import { useEffect, useState } from "react";
import { Link } from "react-router-dom";
import { api, type Proposal } from "@/lib/api";
import { Badge } from "@/components/ui/badge";

export function ProposalsPage() {
  const [list, setList] = useState<Proposal[]>([]);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    api
      .proposals()
      .then(setList)
      .catch((e: Error) => setError(e.message));
  }, []);

  if (error) return <p className="text-destructive">{error}</p>;

  return (
    <div className="space-y-6">
      <h1 className="text-2xl font-semibold">Proposals</h1>
      <ul className="divide-y divide-border rounded-lg border border-border">
        {list.map((p) => (
          <li key={p.id}>
            <Link to={`/proposals/${p.id}`} className="block px-4 py-3 hover:bg-accent/40">
              <div className="flex flex-wrap items-center gap-2">
                <span className="font-mono text-sm">{p.id}</span>
                <Badge variant="outline">{p.disposition}</Badge>
                <Badge variant="secondary">{p.language}</Badge>
                <span className="text-sm">{p.title}</span>
              </div>
              <p className="mt-1 text-xs text-muted-foreground">
                {p.author} · {p.type} · {p.delta_summary}
              </p>
            </Link>
          </li>
        ))}
        {list.length === 0 && (
          <li className="px-4 py-3 text-sm text-muted-foreground">No proposals.</li>
        )}
      </ul>
    </div>
  );
}
