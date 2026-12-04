import React, { useState } from "react";
import type { EditorialBundle } from "../types";

interface ContentLinkedInViewProps {
  readonly onGenerateEditorial: (input: {
    feed_urls: string[];
    custom_topic: string;
    output_dir?: string;
    send_email_digest: boolean;
  }) => Promise<EditorialBundle>;
}

export function ContentLinkedInView({
  onGenerateEditorial,
}: ContentLinkedInViewProps): React.ReactElement {
  const [feedsText, setFeedsText] = useState<string>(
    "https://blog.rust-lang.org/feed.xml\nhttps://hnrss.org/frontpage"
  );
  const [customTopic, setCustomTopic] = useState<string>("");
  const [outputDir, setOutputDir] = useState<string>("./generated-content/articles");
  const [sendEmail, setSendEmail] = useState<boolean>(true);
  const [generating, setGenerating] = useState<boolean>(false);
  const [bundle, setBundle] = useState<EditorialBundle | null>(null);
  const [error, setError] = useState<string | null>(null);

  const handleGenerate = async (e: React.FormEvent): Promise<void> => {
    e.preventDefault();
    const feedUrls = feedsText
      .split(/\r?\n/)
      .map((f) => f.trim())
      .filter(Boolean);

    if (feedUrls.length === 0 && !customTopic.trim()) return;

    setGenerating(true);
    setError(null);
    try {
      const res = await onGenerateEditorial({
        feed_urls: feedUrls,
        custom_topic: customTopic.trim(),
        output_dir: outputDir.trim() || undefined,
        send_email_digest: sendEmail,
      });
      setBundle(res);
    } catch (err) {
      setError(
        err instanceof Error ? err.message : "Editorial studio generation failed"
      );
    } finally {
      setGenerating(false);
    }
  };

  return (
    <div className="andando-stack">
      <form className="andando-card andando-stack" onSubmit={handleGenerate}>
        <div>
          <h3>News → Technical Blog Article &amp; LinkedIn Studio</h3>
          <p className="andando-subtle">
            Ingests live tech/AI RSS feeds or a custom engineering angle, writes a
            practitioner Markdown article onto disk, and parks a punchy LinkedIn post in
            your 1-click Orange Approval Queue.
          </p>
        </div>

        {error && (
          <div role="alert" className="andando-alert andando-alert-red">
            {error}
          </div>
        )}

        <div className="andando-grid-2">
          <label className="andando-field">
            <span>Tech / AI RSS Feeds (one per line)</span>
            <textarea
              rows={3}
              value={feedsText}
              onChange={(e) => setFeedsText(e.target.value)}
            />
          </label>

          <div className="andando-stack">
            <label className="andando-field">
              <span>Editorial Angle or Custom Topic (Optional)</span>
              <input
                placeholder="e.g. Why Rust + DeepSeek beats heavy Python agent stacks"
                value={customTopic}
                onChange={(e) => setCustomTopic(e.target.value)}
              />
            </label>

            <label className="andando-field">
              <span>Markdown Articles Folder on Disk</span>
              <input
                value={outputDir}
                onChange={(e) => setOutputDir(e.target.value)}
              />
            </label>
          </div>
        </div>

        <div className="andando-row-between">
          <label className="andando-checkbox">
            <input
              type="checkbox"
              checked={sendEmail}
              onChange={(e) => setSendEmail(e.target.checked)}
            />
            <span>Email me the article + LinkedIn draft digest</span>
          </label>

          <button
            type="submit"
            disabled={generating}
            className="andando-btn andando-btn-primary"
          >
            {generating ? "Writing Article & LinkedIn Post..." : "Generate Editorial Bundle"}
          </button>
        </div>
      </form>

      {bundle && (
        <div className="andando-grid-2">
          <section className="andando-card andando-stack">
            <div className="andando-row-between">
              <strong>{bundle.article_title}</strong>
              {bundle.saved_article_path && (
                <span className="andando-badge andando-badge-green">
                  Saved on Disk
                </span>
              )}
            </div>
            {bundle.saved_article_path && (
              <div className="andando-subtle">
                File: <code>{bundle.saved_article_path}</code>
              </div>
            )}
            <pre className="andando-output">{bundle.article_markdown}</pre>
          </section>

          <section className="andando-card andando-stack">
            <div className="andando-row-between">
              <strong>LinkedIn Post Draft</strong>
              <span className="andando-badge andando-badge-orange">
                Queued in Approvals ({bundle.queued_linkedin_approval_id.slice(0, 8)})
              </span>
            </div>
            <pre className="andando-output">{bundle.linkedin_post}</pre>
          </section>
        </div>
      )}
    </div>
  );
}
