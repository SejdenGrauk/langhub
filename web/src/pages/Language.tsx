import { useEffect, useState } from "react";
import { Link, useParams } from "react-router-dom";
import { api, type Branch, type Language, type Proposal, type Snapshot } from "@/lib/api";
import { Badge } from "@/components/ui/badge";
import { Card, CardContent, CardHeader, CardTitle } from "@/components/ui/card";

export function LanguagePage() {
  const { id } = useParams();
  const [lang, setLang] = useState<Language | null>(null);
  const [branches, setBranches] = useState<Branch[]>([]);
  const [proposals, setProposals] = useState<Proposal[]>([]);
  const [snap, setSnap] = useState<Snapshot | null>(null);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    if (!id) return;
    Promise.all([api.language(id), api.branches(id), api.proposals(id)])
      .then(([l, b, p]) => {
        setLang(l);
        setBranches(b);
        setProposals(p);
        const main = b.find((x) => x.name === "main") ?? b[0];
        if (main) return api.snapshot(id, main.name).then(setSnap);
      })
      .catch((e: Error) => setError(e.message));
  }, [id]);

  if (error) return <p className="text-destructive">{error}</p>;
  if (!lang) return <p className="text-sm text-muted-foreground">Loading…</p>;

  return (
    <div className="space-y-8">
      <div>
        <h1 className="text-2xl font-semibold">{lang.name || lang.id}</h1>
        <p className="text-sm text-muted-foreground">{lang.description}</p>
      </div>
      <section className="space-y-3">
        <h2 className="text-sm font-medium uppercase tracking-wide text-muted-foreground">
          Branches
        </h2>
        <div className="flex flex-wrap gap-2">
          {branches.map((b) => (
            <Badge key={b.name} variant="secondary">
              {b.name} @ {b.head}
            </Badge>
          ))}
          {branches.length === 0 && (
            <p className="text-sm text-muted-foreground">No branches yet.</p>
          )}
        </div>
      </section>
      {snap && (
        <Card>
          <CardHeader>
            <CardTitle className="text-base">
              Snapshot {snap.language}/{snap.branch} {snap.version}
            </CardTitle>
          </CardHeader>
          <CardContent className="space-y-2 text-sm">
            <p>
              gold {snap.gold.length} · ill-formed {snap.illformed.length}
            </p>
            <details>
              <summary className="cursor-pointer text-muted-foreground">spec JSON</summary>
              <pre className="mt-2 max-h-80 overflow-auto rounded-md bg-muted p-3 text-xs">
                {JSON.stringify(snap.spec, null, 2)}
              </pre>
            </details>
          </CardContent>
        </Card>
      )}
      <section className="space-y-3">
        <h2 className="text-sm font-medium uppercase tracking-wide text-muted-foreground">
          Proposals
        </h2>
        <ul className="divide-y divide-border rounded-lg border border-border">
          {proposals.map((p) => (
            <li key={p.id}>
              <Link to={`/proposals/${p.id}`} className="block px-4 py-3 hover:bg-accent/40">
                <div className="flex flex-wrap items-center gap-2">
                  <span className="font-mono text-sm">{p.id}</span>
                  <Badge variant="outline">{p.disposition}</Badge>
                  <span className="text-sm">{p.title}</span>
                </div>
                <p className="mt-1 text-xs text-muted-foreground">
                  {p.change} · {p.delta_summary}
                </p>
              </Link>
            </li>
          ))}
          {proposals.length === 0 && (
            <li className="px-4 py-3 text-sm text-muted-foreground">None yet.</li>
          )}
        </ul>
      </section>
    </div>
  );
}
