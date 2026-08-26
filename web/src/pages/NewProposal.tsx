import { useEffect, useState, type FormEvent } from "react";
import { Link, useNavigate } from "react-router-dom";
import { api } from "@/lib/api";
import { useAuth } from "@/lib/auth";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { Label } from "@/components/ui/label";
import { Textarea } from "@/components/ui/textarea";

export function NewProposalPage() {
  const { user, ready } = useAuth();
  const nav = useNavigate();
  const [title, setTitle] = useState("");
  const [kind, setKind] = useState("lexicon");
  const [language, setLanguage] = useState("");
  const [change, setChange] = useState("additive");
  const [notes, setNotes] = useState("");
  const [kinds, setKinds] = useState<string[]>([]);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);

  useEffect(() => {
    api
      .meta()
      .then((m) => setKinds(m.kinds))
      .catch(() => setKinds(["lexicon", "morphology", "syntax"]));
    api
      .languages()
      .then((ls) => {
        if (ls[0] && !language) setLanguage(ls[0].id);
      })
      .catch(() => {});
  }, []);

  if (ready && !user) {
    return (
      <p className="text-sm">
        <Link className="underline" to="/login">
          Sign in
        </Link>{" "}
        to propose a change.
      </p>
    );
  }

  async function onSubmit(e: FormEvent) {
    e.preventDefault();
    setBusy(true);
    setError(null);
    try {
      const p = await api.createProposal({
        title,
        type: kind,
        language,
        change,
        notes,
      });
      nav(`/proposals/${p.id}`);
    } catch (err) {
      setError(err instanceof Error ? err.message : "failed");
    } finally {
      setBusy(false);
    }
  }

  return (
    <form onSubmit={(e) => void onSubmit(e)} className="mx-auto max-w-lg space-y-4">
      <h1 className="text-2xl font-semibold">New proposal</h1>
      <div className="space-y-1">
        <Label htmlFor="title">Title</Label>
        <Input id="title" required value={title} onChange={(e) => setTitle(e.target.value)} />
      </div>
      <div className="grid grid-cols-2 gap-4">
        <div className="space-y-1">
          <Label htmlFor="type">Type</Label>
          <select
            id="type"
            className="h-9 w-full rounded-md border border-input bg-background px-2 text-sm"
            value={kind}
            onChange={(e) => setKind(e.target.value)}
          >
            {(kinds.length ? kinds : [kind]).map((k) => (
              <option key={k} value={k}>
                {k}
              </option>
            ))}
          </select>
        </div>
        <div className="space-y-1">
          <Label htmlFor="change">Change</Label>
          <select
            id="change"
            className="h-9 w-full rounded-md border border-input bg-background px-2 text-sm"
            value={change}
            onChange={(e) => setChange(e.target.value)}
          >
            <option value="additive">additive</option>
            <option value="incompatible">incompatible</option>
            <option value="generation">generation</option>
          </select>
        </div>
      </div>
      <div className="space-y-1">
        <Label htmlFor="language">Language</Label>
        <Input
          id="language"
          required
          value={language}
          onChange={(e) => setLanguage(e.target.value)}
        />
      </div>
      <div className="space-y-1">
        <Label htmlFor="notes">Notes</Label>
        <Textarea id="notes" value={notes} onChange={(e) => setNotes(e.target.value)} />
      </div>
      {error && <p className="text-sm text-destructive">{error}</p>}
      <Button type="submit" disabled={busy}>
        Create draft
      </Button>
    </form>
  );
}
