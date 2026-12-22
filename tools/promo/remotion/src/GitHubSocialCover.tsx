import React from "react";
import { AbsoluteFill, Img, staticFile } from "remotion";
import { WallpaperBackdrop } from "./components/WallpaperBackdrop";

/**
 * Clean 1280x640 (2:1) GitHub Social Preview cover image — ZERO text,
 * just the uncropped Rust Slack window centered over the real sunset harbor backdrop.
 */
export const GitHubSocialCover: React.FC = () => {
  return (
    <AbsoluteFill>
      <WallpaperBackdrop blurPx={16} dimOpacity={0.22} />

      <AbsoluteFill
        style={{
          display: "flex",
          alignItems: "center",
          justifyContent: "center",
        }}
      >
        {/* Exact uncropped Rust Slack window (1350:890 -> 820 x 540 exact aspect!) */}
        <div
          style={{
            width: 820,
            height: 540,
            borderRadius: 12,
            overflow: "hidden",
            border: "1px solid rgba(255, 255, 255, 0.18)",
            boxShadow: "0 24px 56px rgba(0, 0, 0, 0.56)",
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
