import { useEffect, useState, type FormEvent } from "react";
import { Link, useParams } from "react-router-dom";
import { api, type Comment, type Proposal, type Revision, type Thread } from "@/lib/api";
import { useAuth } from "@/lib/auth";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { Label } from "@/components/ui/label";
import { Textarea } from "@/components/ui/textarea";

function stamp(at: unknown): string {
  if (typeof at === "string") return at;
  return JSON.stringify(at);
}

function CommentBlock({
  c,
  depth,
  onReply,
}: {
  c: Comment;
  depth: number;
  onReply: (id: string) => void;
}) {
  return (
    <div className={depth ? "ml-6 border-l border-border pl-4" : ""}>
      <div className="flex flex-wrap items-center gap-2 text-xs text-muted-foreground">
        <span className="font-medium text-foreground">{c.author}</span>
        <span>rev:{c.rev_n}</span>
        <span className="font-mono">{c.path ?? "whole proposal"}</span>
        {c.outdated && <Badge variant="outline">outdated</Badge>}
        <span>{stamp(c.at)}</span>
        <button type="button" className="underline" onClick={() => onReply(c.id)}>
          reply
        </button>
      </div>
      {c.quote && (
        <pre className="mt-1 overflow-auto rounded bg-muted px-2 py-1 text-xs">{c.quote}</pre>
      )}
      <p className="mt-1 text-sm">{c.body}</p>
    </div>
  );
}

export function ProposalPage() {
  const { id } = useParams();
  const { user } = useAuth();
  const [p, setP] = useState<Proposal | null>(null);
  const [threads, setThreads] = useState<Thread[]>([]);
  const [hist, setHist] = useState<Revision[]>([]);
  const [error, setError] = useState<string | null>(null);
  const [body, setBody] = useState("");
  const [path, setPath] = useState("");
  const [parent, setParent] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);

  async function load() {
    if (!id) return;
    const [prop, comments, history] = await Promise.all([
      api.proposal(id),
      api.comments(id),
      api.history(id),
    ]);
    setP(prop);
    setThreads(comments);
    setHist(history);
  }

  useEffect(() => {
    load().catch((e: Error) => setError(e.message));
  }, [id]);

  async function onComment(e: FormEvent) {
    e.preventDefault();
    if (!id) return;
    setBusy(true);
    setError(null);
    try {
      await api.addComment(id, {
        body,
        path: path.trim() || undefined,
        parent: parent ?? undefined,
      });
      setBody("");
      setPath("");
      setParent(null);
      await load();
    } catch (err) {
      setError(err instanceof Error ? err.message : "failed");
    } finally {
      setBusy(false);
    }
  }

  async function setDisp(kind: "accept" | "reject" | "withdraw") {
    if (!id) return;
    setBusy(true);
    try {
      const next =
        kind === "accept"
          ? await api.accept(id)
          : kind === "reject"
            ? await api.reject(id)
            : await api.withdraw(id);
      setP(next);
    } catch (err) {
      setError(err instanceof Error ? err.message : "failed");
    } finally {
      setBusy(false);
    }
  }

  if (!p) return <p className="text-sm text-muted-foreground">{error ?? "Loading…"}</p>;

  return (
    <div className="space-y-8">
      <div className="space-y-2">
        <div className="flex flex-wrap items-center gap-2">
          <span className="font-mono text-sm">{p.id}</span>
          <Badge variant="outline">{p.disposition}</Badge>
          <Badge variant="secondary">{p.language}</Badge>
          <Badge variant="secondary">{p.change}</Badge>
        </div>
        <h1 className="text-2xl font-semibold">{p.title}</h1>
        <p className="text-sm text-muted-foreground">
          {p.author} · {p.created} · {p.type} · {p.delta_summary}
        </p>
        {p.language && (
          <p className="text-sm">
            <Link className="underline" to={`/l/${p.language}`}>
              {p.language}
            </Link>
          </p>
        )}
      </div>

      {p.notes && (
        <section>
          <h2 className="mb-2 text-sm font-medium uppercase tracking-wide text-muted-foreground">
            Notes
          </h2>
          <p className="whitespace-pre-wrap text-sm">{p.notes}</p>
        </section>
      )}

      <section>
        <h2 className="mb-2 text-sm font-medium uppercase tracking-wide text-muted-foreground">
          Delta
        </h2>
        <pre className="max-h-80 overflow-auto rounded-md bg-muted p-3 text-xs">
          {JSON.stringify(p.delta, null, 2)}
        </pre>
      </section>

      {user?.role === "maintainer" && p.disposition === "draft" && (
        <div className="flex gap-2">
          <Button size="sm" disabled={busy} onClick={() => void setDisp("accept")}>
            Accept
          </Button>
          <Button
            size="sm"
            variant="destructive"
            disabled={busy}
            onClick={() => void setDisp("reject")}
          >
            Reject
          </Button>
        </div>
      )}
      {user && user.username === p.author && p.disposition === "draft" && (
        <Button size="sm" variant="outline" disabled={busy} onClick={() => void setDisp("withdraw")}>
          Withdraw
        </Button>
      )}

      <section className="space-y-3">
        <h2 className="text-sm font-medium uppercase tracking-wide text-muted-foreground">
          History
        </h2>
        <ul className="space-y-1 text-sm">
          {hist.map((r) => (
            <li key={r.id} className="text-muted-foreground">
              rev {r.n} · {r.kind} · {r.author} · {r.note} · {stamp(r.at)}
            </li>
          ))}
        </ul>
      </section>

      <section className="space-y-4">
        <h2 className="text-sm font-medium uppercase tracking-wide text-muted-foreground">
          Discussion
        </h2>
        <div className="space-y-6">
          {threads.map((t) => (
            <div key={t.root.id} className="space-y-3">
              <CommentBlock c={t.root} depth={0} onReply={setParent} />
              {t.replies.map((r) => (
                <CommentBlock key={r.id} c={r} depth={1} onReply={setParent} />
              ))}
            </div>
          ))}
          {threads.length === 0 && (
            <p className="text-sm text-muted-foreground">No comments yet.</p>
          )}
        </div>

        {user ? (
          <form onSubmit={(e) => void onComment(e)} className="space-y-3 rounded-lg border p-4">
            {parent && (
              <p className="text-xs text-muted-foreground">
                Replying to {parent}{" "}
                <button type="button" className="underline" onClick={() => setParent(null)}>
                  cancel
                </button>
              </p>
            )}
            <div className="space-y-1">
              <Label htmlFor="path">Path (optional)</Label>
              <Input
                id="path"
                placeholder="delta.add_root.id=SAY or /notes"
                value={path}
                onChange={(e) => setPath(e.target.value)}
              />
            </div>
            <div className="space-y-1">
              <Label htmlFor="body">Comment</Label>
              <Textarea
                id="body"
                required
                value={body}
                onChange={(e) => setBody(e.target.value)}
              />
            </div>
            {error && <p className="text-sm text-destructive">{error}</p>}
            <Button type="submit" disabled={busy}>
              Post
            </Button>
          </form>
        ) : (
          <p className="text-sm text-muted-foreground">
            <Link className="underline" to="/login">
              Sign in
            </Link>{" "}
            to comment.
          </p>
        )}
      </section>
    </div>
  );
}
