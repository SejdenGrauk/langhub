import { BrowserRouter, Navigate, Route, Routes } from "react-router-dom";
import { AuthProvider } from "@/lib/auth";
import { Layout } from "@/components/layout";
import { HomePage } from "@/pages/Home";
import { LanguagePage } from "@/pages/Language";
import { ProposalsPage } from "@/pages/Proposals";
import { ProposalPage } from "@/pages/Proposal";
import { NewProposalPage } from "@/pages/NewProposal";
import { LoginPage } from "@/pages/Login";
import { RegisterPage } from "@/pages/Register";

export default function App() {
  return (
    <AuthProvider>
      <BrowserRouter>
        <Routes>
          <Route element={<Layout />}>
            <Route path="/" element={<HomePage />} />
            <Route path="/l/:id" element={<LanguagePage />} />
            <Route path="/proposals" element={<ProposalsPage />} />
            <Route path="/proposals/new" element={<NewProposalPage />} />
            <Route path="/proposals/:id" element={<ProposalPage />} />
            <Route path="/login" element={<LoginPage />} />
            <Route path="/register" element={<RegisterPage />} />
            <Route path="*" element={<Navigate to="/" replace />} />
          </Route>
        </Routes>
      </BrowserRouter>
    </AuthProvider>
  );
}
