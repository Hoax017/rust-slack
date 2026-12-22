import React from "react";
import { AbsoluteFill, Img, staticFile } from "remotion";
import { WallpaperBackdrop } from "./components/WallpaperBackdrop";

const FONT_SANS =
  '-apple-system, BlinkMacSystemFont, "SF Pro Display", "SF Pro Text", system-ui, sans-serif';

/**
 * Clean 1920x1080 Social Poster Thumbnail using the user's real sunset wallpaper
 * and the exact uncropped fast_slack window (zero neon glow, zero cut edges).
 */
export const FastSlackThumbnail: React.FC = () => {
  return (
    <AbsoluteFill style={{ fontFamily: FONT_SANS }}>
      <WallpaperBackdrop blurPx={18} dimOpacity={0.34} />

      <AbsoluteFill
        style={{
          display: "flex",
          flexDirection: "row",
          alignItems: "center",
          justifyContent: "space-between",
          padding: "72px 84px",
          gap: 56,
        }}
      >
        {/* Left editorial typography */}
        <div
          style={{
            display: "flex",
            flexDirection: "column",
            alignItems: "flex-start",
            maxWidth: 640,
          }}
        >
          <div
            style={{
              backgroundColor: "rgba(15, 17, 23, 0.80)",
              backdropFilter: "blur(16px)",
              border: "1px solid rgba(255, 255, 255, 0.14)",
              borderRadius: 999,
              padding: "7px 18px",
              fontSize: 15,
              fontWeight: 600,
              letterSpacing: "0.08em",
              color: "rgba(241, 245, 249, 0.92)",
              marginBottom: 28,
            }}
          >
            NATIVE RUST · ZERO WEBVIEWS
          </div>

          <div
            style={{
              fontSize: 54,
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
              fontSize: 96,
              fontWeight: 800,
              color: "#F87171",
              letterSpacing: "-0.035em",
              lineHeight: 1.02,
              marginBottom: 20,
            }}
          >
            1.17 GB.
          </div>

          <div
            style={{
              fontSize: 54,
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
              fontSize: 102,
              fontWeight: 800,
              color: "#4ADE80",
              letterSpacing: "-0.035em",
              lineHeight: 1.0,
              marginBottom: 32,
            }}
          >
            70 MB.
          </div>

          <div
            style={{
              fontSize: 21,
              fontWeight: 500,
              color: "rgba(226, 232, 240, 0.88)",
            }}
          >
            16.6× less RAM · 3.3× faster launch · 0.0% idle CPU
          </div>
        </div>

        {/* Right: exact uncropped fast_slack window (1350x890 -> 1080x712 exact aspect!) */}
        <div
          style={{
            width: 1080,
            height: 712,
            borderRadius: 14,
            overflow: "hidden",
            border: "1px solid rgba(255, 255, 255, 0.18)",
            boxShadow: "0 28px 64px rgba(0, 0, 0, 0.56)",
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
