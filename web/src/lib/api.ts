export type Role = "user" | "maintainer";

export type User = {
  username: string;
  display_name: string;
  role: Role;
  created: string;
};

export type Language = {
  id: string;
  name: string;
  description: string;
};

export type Branch = {
  language: string;
  name: string;
  head: string;
};

export type Proposal = {
  id: string;
  title: string;
  type: string;
  author: string;
  created: string;
  disposition: string;
  language: string;
  change: string;
  requires: string[];
  supersedes: string[];
  owns: string[];
  delta: unknown;
  delta_summary: string;
  notes: string;
};

export type Comment = {
  id: string;
  slp_id: string;
  revision_id: string;
  rev_n: number;
  parent: string | null;
  path: string | null;
  quote: string | null;
  author: string;
  body: string;
  at: unknown;
  outdated: boolean;
};

export type Thread = {
  root: Comment;
  replies: Comment[];
};

export type Revision = {
  id: string;
  slp_id: string;
  n: number;
  kind: string;
  author: string;
  note: string;
  at: unknown;
  snapshot: unknown;
};

export type Snapshot = {
  language: string;
  branch: string;
  version: string;
  spec: unknown;
  gold: { id: string; utterance: string; sexpr: string; slp?: string | null }[];
  illformed: { id: string; utterance: string; slp?: string | null }[];
};

export class ApiError extends Error {
  status: number;
  constructor(status: number, message: string) {
    super(message);
    this.status = status;
  }
}

async function request<T>(path: string, init?: RequestInit): Promise<T> {
  const res = await fetch(path, {
    credentials: "include",
    headers: {
      "content-type": "application/json",
      ...(init?.headers ?? {}),
    },
    ...init,
  });
  const text = await res.text();
  const data = text ? JSON.parse(text) : null;
  if (!res.ok) {
    throw new ApiError(res.status, data?.error ?? res.statusText);
  }
  return data as T;
}

export const api = {
  me: () => request<{ user: User | null }>("/api/me"),
  register: (username: string, password: string, display_name?: string) =>
    request<User>("/api/auth/register", {
      method: "POST",
      body: JSON.stringify({ username, password, display_name }),
    }),
  login: (username: string, password: string) =>
    request<User>("/api/auth/login", {
      method: "POST",
      body: JSON.stringify({ username, password }),
    }),
  logout: () => request<{ ok: boolean }>("/api/auth/logout", { method: "POST" }),
  languages: () => request<Language[]>("/api/languages"),
  language: (id: string) => request<Language>(`/api/languages/${id}`),
  branches: (id: string) => request<Branch[]>(`/api/languages/${id}/branches`),
  snapshot: (id: string, branch: string) =>
    request<Snapshot>(`/api/languages/${id}/branches/${branch}/snapshot`),
  proposals: (language?: string) =>
    request<Proposal[]>(
      language ? `/api/proposals?language=${encodeURIComponent(language)}` : "/api/proposals",
    ),
  proposal: (id: string) => request<Proposal>(`/api/proposals/${id}`),
  createProposal: (body: {
    title: string;
    type: string;
    language: string;
    change?: string;
    notes?: string;
    requires?: string[];
    supersedes?: string[];
  }) =>
    request<Proposal>("/api/proposals", {
      method: "POST",
      body: JSON.stringify(body),
    }),
  comments: (id: string) => request<Thread[]>(`/api/proposals/${id}/comments`),
  addComment: (
    id: string,
    body: { body: string; path?: string; parent?: string; rev?: number },
  ) =>
    request<Comment>(`/api/proposals/${id}/comments`, {
      method: "POST",
      body: JSON.stringify(body),
    }),
  history: (id: string) => request<Revision[]>(`/api/proposals/${id}/history`),
  accept: (id: string, note?: string) =>
    request<Proposal>(`/api/proposals/${id}/accept`, {
      method: "POST",
      body: JSON.stringify({ note: note ?? "" }),
    }),
  reject: (id: string, note?: string) =>
    request<Proposal>(`/api/proposals/${id}/reject`, {
      method: "POST",
      body: JSON.stringify({ note: note ?? "" }),
    }),
  withdraw: (id: string, note?: string) =>
    request<Proposal>(`/api/proposals/${id}/withdraw`, {
      method: "POST",
      body: JSON.stringify({ note: note ?? "" }),
    }),
  meta: () => request<{ kinds: string[] }>("/api/meta"),
};
