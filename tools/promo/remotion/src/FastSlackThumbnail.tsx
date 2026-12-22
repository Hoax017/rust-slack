import React from "react";
import { AbsoluteFill, Img, staticFile } from "remotion";
import { WallpaperBackdrop } from "./components/WallpaperBackdrop";
import { FONT_DISPLAY, FONT_MONO, FONT_SANS } from "./fonts";

/**
 * True 4K (3840x2160) Social Poster Thumbnail using the user's real sunset wallpaper
 * and the exact uncropped Rust Slack window (zero glow, zero cut edges).
 */
export const FastSlackThumbnail: React.FC = () => {
  return (
    <AbsoluteFill style={{ fontFamily: FONT_SANS }}>
      <WallpaperBackdrop blurPx={36} dimOpacity={0.34} />

      <AbsoluteFill
        style={{
          display: "flex",
          flexDirection: "row",
          alignItems: "center",
          justifyContent: "space-between",
          padding: "144px 168px",
          gap: 112,
        }}
      >
        <div
          style={{
            display: "flex",
            flexDirection: "column",
            alignItems: "flex-start",
            maxWidth: 1280,
          }}
        >
          <div
            style={{
              fontFamily: FONT_MONO,
              backgroundColor: "rgba(15, 17, 23, 0.80)",
              backdropFilter: "blur(32px)",
              border: "2px solid rgba(255, 255, 255, 0.14)",
              borderRadius: 999,
              padding: "14px 36px",
              fontSize: 28,
              fontWeight: 700,
              letterSpacing: "0.06em",
              color: "rgba(241, 245, 249, 0.92)",
              marginBottom: 56,
            }}
          >
            RUST SLACK · ZERO WEBVIEWS
          </div>

          <div
            style={{
              fontFamily: FONT_DISPLAY,
              fontSize: 108,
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
              fontSize: 192,
              fontWeight: 700,
              color: "#F87171",
              letterSpacing: "-0.035em",
              lineHeight: 1.02,
              marginBottom: 40,
            }}
          >
            1.17 GB.
          </div>

          <div
            style={{
              fontFamily: FONT_DISPLAY,
              fontSize: 108,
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
              fontSize: 204,
              fontWeight: 700,
              color: "#4ADE80",
              letterSpacing: "-0.035em",
              lineHeight: 1.0,
              marginBottom: 64,
            }}
          >
            70 MB.
          </div>

          <div
            style={{
              fontSize: 42,
              fontWeight: 500,
              color: "rgba(226, 232, 240, 0.88)",
            }}
          >
            16.6× less RAM · 3.3× faster launch · 0.0% idle CPU
          </div>
        </div>

        {/* Exact uncropped Rust Slack window (1350x890 -> 2160x1424 exact aspect at 4K!) */}
        <div
          style={{
            width: 2160,
            height: 1424,
            borderRadius: 28,
            overflow: "hidden",
            border: "2px solid rgba(255, 255, 255, 0.18)",
            boxShadow: "0 56px 128px rgba(0, 0, 0, 0.56)",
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
