import React from "react";
import { AbsoluteFill, Img, staticFile } from "remotion";
import { WallpaperBackdrop } from "./components/WallpaperBackdrop";
import { FONT_DISPLAY, FONT_MONO, FONT_SANS } from "./fonts";

/**
 * 1280x640 (2:1) GitHub Social Preview cover image matching the neevash.com typography
 * and real sunset harbor backdrop — safe margins for GitHub, X, and LinkedIn link cards.
 */
export const GitHubSocialCover: React.FC = () => {
  return (
    <AbsoluteFill style={{ fontFamily: FONT_SANS }}>
      <WallpaperBackdrop blurPx={18} dimOpacity={0.36} />

      <AbsoluteFill
        style={{
          display: "flex",
          flexDirection: "row",
          alignItems: "center",
          justifyContent: "space-between",
          padding: "56px 64px",
          gap: 44,
        }}
      >
        {/* Left: Clean geometric copy */}
        <div
          style={{
            display: "flex",
            flexDirection: "column",
            alignItems: "flex-start",
            maxWidth: 480,
          }}
        >
          <div
            style={{
              fontFamily: FONT_MONO,
              backgroundColor: "rgba(15, 17, 23, 0.80)",
              backdropFilter: "blur(16px)",
              border: "1px solid rgba(255, 255, 255, 0.14)",
              borderRadius: 999,
              padding: "6px 16px",
              fontSize: 13,
              fontWeight: 700,
              letterSpacing: "0.06em",
              color: "rgba(241, 245, 249, 0.92)",
              marginBottom: 24,
            }}
          >
            RUST SLACK · ZERO WEBVIEWS
          </div>

          <div
            style={{
              fontFamily: FONT_DISPLAY,
              fontSize: 44,
              fontWeight: 600,
              color: "rgba(241, 245, 249, 0.94)",
              letterSpacing: "-0.025em",
              lineHeight: 1.08,
            }}
          >
            Slack uses
          </div>
          <div
            style={{
              fontFamily: FONT_DISPLAY,
              fontSize: 78,
              fontWeight: 700,
              color: "#F87171",
              letterSpacing: "-0.035em",
              lineHeight: 1.0,
              marginBottom: 16,
            }}
          >
            1.17 GB.
          </div>

          <div
            style={{
              fontFamily: FONT_DISPLAY,
              fontSize: 44,
              fontWeight: 600,
              color: "rgba(241, 245, 249, 0.94)",
              letterSpacing: "-0.025em",
              lineHeight: 1.08,
            }}
          >
            This one uses
          </div>
          <div
            style={{
              fontFamily: FONT_DISPLAY,
              fontSize: 82,
              fontWeight: 700,
              color: "#4ADE80",
              letterSpacing: "-0.035em",
              lineHeight: 0.98,
              marginBottom: 26,
            }}
          >
            70 MB.
          </div>

          <div
            style={{
              fontSize: 16,
              fontWeight: 500,
              color: "rgba(226, 232, 240, 0.86)",
            }}
          >
            16.6× less RAM · 3.3× faster launch · 0.0% idle CPU
          </div>
        </div>

        {/* Right: Exact uncropped Rust Slack window (1350:890 -> 670 x 442 exact aspect!) */}
        <div
          style={{
            width: 670,
            height: 442,
            borderRadius: 12,
            overflow: "hidden",
            border: "1px solid rgba(255, 255, 255, 0.18)",
            boxShadow: "0 24px 52px rgba(0, 0, 0, 0.56)",
            flexShrink: 0,
            backgroundColor: "#131a38",
          }}
        >
          <Img
            src={staticFile("fast_slack_window.png")}
            style={{
              width: "100%",
              height: "100%",
              objectFit: "contain",
              display: "block",
            }}
          />
        </div>
      </AbsoluteFill>
    </AbsoluteFill>
  );
};
