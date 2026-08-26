import { Link, NavLink, Outlet } from "react-router-dom";
import { useAuth } from "@/lib/auth";
import { Button } from "@/components/ui/button";

export function Layout() {
  const { user, logout } = useAuth();
  return (
    <div className="min-h-screen bg-background text-foreground">
      <header className="border-b border-border">
        <div className="mx-auto flex max-w-5xl items-center justify-between gap-4 px-4 py-3">
          <Link to="/" className="text-sm font-semibold tracking-tight">
            langhub
          </Link>
          <nav className="flex items-center gap-4 text-sm">
            <NavLink to="/" className="text-muted-foreground hover:text-foreground">
              Languages
            </NavLink>
            <NavLink to="/proposals" className="text-muted-foreground hover:text-foreground">
              Proposals
            </NavLink>
            {user ? (
              <>
                <NavLink to="/proposals/new" className="text-muted-foreground hover:text-foreground">
                  Propose
                </NavLink>
                <span className="text-muted-foreground">{user.username}</span>
                <Button variant="outline" size="sm" onClick={() => void logout()}>
                  Sign out
                </Button>
              </>
            ) : (
              <>
                <NavLink to="/login">
                  <Button variant="ghost" size="sm">
                    Sign in
                  </Button>
                </NavLink>
                <NavLink to="/register">
                  <Button size="sm">Create account</Button>
                </NavLink>
              </>
            )}
          </nav>
        </div>
      </header>
      <main className="mx-auto max-w-5xl px-4 py-8">
        <Outlet />
      </main>
    </div>
  );
}
