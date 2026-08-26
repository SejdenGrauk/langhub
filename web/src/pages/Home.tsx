import { useEffect, useState } from "react";
import { Link } from "react-router-dom";
import { api, type Language } from "@/lib/api";
import { Card, CardContent, CardDescription, CardHeader, CardTitle } from "@/components/ui/card";

export function HomePage() {
  const [langs, setLangs] = useState<Language[]>([]);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    api
      .languages()
      .then(setLangs)
      .catch((e: Error) => setError(e.message));
  }, []);

  if (error) return <p className="text-destructive">{error}</p>;

  return (
    <div className="space-y-6">
      <div>
        <h1 className="text-2xl font-semibold tracking-tight">Languages</h1>
        <p className="mt-1 text-sm text-muted-foreground">
          Specs, branches, and change proposals. Reading is public; an account is required to
          propose or comment.
        </p>
      </div>
      {langs.length === 0 ? (
        <p className="text-sm text-muted-foreground">No languages in this hub yet.</p>
      ) : (
        <div className="grid gap-4 sm:grid-cols-2">
          {langs.map((l) => (
            <Link key={l.id} to={`/l/${l.id}`}>
              <Card className="h-full hover:bg-accent/40">
                <CardHeader>
                  <CardTitle>{l.name || l.id}</CardTitle>
                  <CardDescription>{l.id}</CardDescription>
                </CardHeader>
                <CardContent>
                  <p className="text-sm text-muted-foreground">{l.description || "—"}</p>
                </CardContent>
              </Card>
            </Link>
          ))}
        </div>
      )}
    </div>
  );
}
