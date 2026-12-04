import React, { useState } from "react";
import type {
  MatchedJobOpportunity,
  WebsiteRedesignReport,
} from "../types";

interface GrowthLeadsViewProps {
  readonly onAuditWebsites: (input: {
    urls: string[];
    queue_outreach_approvals: boolean;
    send_email_digest: boolean;
  }) => Promise<readonly WebsiteRedesignReport[]>;
  readonly onMatchJobs: (input: {
    feed_url: string;
    keywords: string[];
    min_score: number;
    queue_applications: boolean;
  }) => Promise<readonly MatchedJobOpportunity[]>;
}

export function GrowthLeadsView({
  onAuditWebsites,
  onMatchJobs,
}: GrowthLeadsViewProps): React.ReactElement {
  const [urlsText, setUrlsText] = useState<string>("");
  const [queueOutreach, setQueueOutreach] = useState<boolean>(true);
  const [sendEmailDigest, setSendEmailDigest] = useState<boolean>(true);
  const [auditing, setAuditing] = useState<boolean>(false);
  const [leadReports, setLeadReports] = useState<readonly WebsiteRedesignReport[]>([]);

  const [feedUrl, setFeedUrl] = useState<string>("https://weworkremotely.com/categories/remote-back-end-programming-jobs.rss");
  const [keywordsText, setKeywordsText] = useState<string>(
    "laravel, nestjs, adonis, spring boot, rust, clean architecture"
  );
  const [minScore, setMinScore] = useState<number>(35);
  const [matching, setMatching] = useState<boolean>(false);
  const [matchedJobs, setMatchedJobs] = useState<readonly MatchedJobOpportunity[]>([]);
  const [error, setError] = useState<string | null>(null);

  const handleAudit = async (e: React.FormEvent): Promise<void> => {
    e.preventDefault();
    const urls = urlsText
      .split(/\r?\n/)
      .map((u) => u.trim())
      .filter(Boolean);
    if (urls.length === 0) return;

    setAuditing(true);
    setError(null);
    try {
      const res = await onAuditWebsites({
        urls,
        queue_outreach_approvals: queueOutreach,
        send_email_digest: sendEmailDigest,
      });
      setLeadReports(res);
    } catch (err) {
      setError(err instanceof Error ? err.message : "Website audit failed");
    } finally {
      setAuditing(false);
    }
  };

  const handleMatchJobs = async (e: React.FormEvent): Promise<void> => {
    e.preventDefault();
    if (!feedUrl.trim()) return;
    setMatching(true);
    setError(null);
    try {
      const keywords = keywordsText
        .split(",")
        .map((k) => k.trim())
        .filter(Boolean);
      const res = await onMatchJobs({
        feed_url: feedUrl.trim(),
        keywords,
        min_score: minScore,
        queue_applications: true,
      });
      setMatchedJobs(res);
    } catch (err) {
      setError(err instanceof Error ? err.message : "Job feed matching failed");
    } finally {
      setMatching(false);
    }
  };

  return (
    <div className="andando-grid-2">
      <section className="andando-card andando-stack">
        <h3>Client Website Redesign Scanner</h3>
        <p className="andando-subtle">
          Audits target business websites concurrently (HTTPS, TTFB speed, mobile
          viewport, SEO tags, legacy stack), ranks redesign urgency (/100), and drafts
          consultative outreach in Orange Approvals.
        </p>

        {error && (
          <div role="alert" className="andando-alert andando-alert-red">
            {error}
          </div>
        )}

        <form className="andando-stack" onSubmit={handleAudit}>
          <label className="andando-field">
            <span>Target Company URLs (one per line)</span>
            <textarea
              rows={4}
              placeholder={"https://cabinet-exemple.fr\nhttps://clinique-locale.sn"}
              value={urlsText}
              onChange={(e) => setUrlsText(e.target.value)}
            />
          </label>

          <label className="andando-checkbox">
            <input
              type="checkbox"
              checked={queueOutreach}
              onChange={(e) => setQueueOutreach(e.target.checked)}
            />
            <span>Queue personalized outreach emails in 1-click Orange Approvals</span>
          </label>

          <label className="andando-checkbox">
            <input
              type="checkbox"
              checked={sendEmailDigest}
              onChange={(e) => setSendEmailDigest(e.target.checked)}
            />
            <span>Send HTML lead scorecard report by Email</span>
          </label>

          <button
            type="submit"
            disabled={auditing || !urlsText.trim()}
            className="andando-btn andando-btn-primary"
          >
            {auditing ? "Scanning Websites..." : "Audit & Score Redesign Leads"}
          </button>
        </form>

        {leadReports.map((lead) => (
          <article key={lead.url} className="andando-card andando-stack">
            <div className="andando-row-between">
              <strong>{lead.url}</strong>
              <span className="andando-badge andando-badge-green">
                Redesign Score: {lead.opportunity_score}/100
              </span>
            </div>
            <div className="andando-subtle">
              {lead.findings.join(" • ") || "Modern baseline"}
            </div>
            <pre className="andando-output">{lead.outreach_draft}</pre>
          </article>
        ))}
      </section>

      <section className="andando-card andando-stack">
        <h3>Career &amp; Freelance Feed Matcher</h3>
        <p className="andando-subtle">
          Scans RSS/Atom job &amp; freelance feeds, scores matches against your
          polyglot Clean Architecture profile, and prepares tailored pitches.
        </p>

        <form className="andando-stack" onSubmit={handleMatchJobs}>
          <label className="andando-field">
            <span>RSS / Atom Job Feed URL</span>
            <input
              value={feedUrl}
              onChange={(e) => setFeedUrl(e.target.value)}
              required
            />
          </label>

          <label className="andando-field">
            <span>Stack Keywords (comma-separated)</span>
            <input
              value={keywordsText}
              onChange={(e) => setKeywordsText(e.target.value)}
            />
          </label>

          <label className="andando-field">
            <span>Minimum Match Score ({minScore}%)</span>
            <input
              type="number"
              min={10}
              max={95}
              value={minScore}
              onChange={(e) => setMinScore(Number(e.target.value))}
            />
          </label>

          <button
            type="submit"
            disabled={matching || !feedUrl.trim()}
            className="andando-btn andando-btn-primary"
          >
            {matching ? "Matching Roles..." : "Scan & Match Opportunities"}
          </button>
        </form>

        {matchedJobs.map((job) => (
          <article key={job.listing.link} className="andando-card andando-stack">
            <div className="andando-row-between">
              <strong>{job.listing.title}</strong>
              <span className="andando-badge andando-badge-green">
                {job.match_score}% Match
              </span>
            </div>
            <div className="andando-subtle">
              Matched: {job.matched_keywords.join(", ")}
            </div>
            <pre className="andando-output">{job.tailored_pitch}</pre>
          </article>
        ))}
      </section>
    </div>
  );
}
