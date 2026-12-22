import React from "react";
import {
  AbsoluteFill,
  OffthreadVideo,
  interpolate,
  spring,
  staticFile,
  useCurrentFrame,
  useVideoConfig,
} from "remotion";
import { WallpaperBackdrop } from "../components/WallpaperBackdrop";
import { FONT_DISPLAY, FONT_MONO, FONT_SANS } from "../fonts";

/**
 * Scene 1 (0.00s – 8.00s / 480 frames @ 60fps, True 4K 3840x2160):
 * Opens IMMEDIATELY on the real side-by-side cold start of Slack vs Rust Slack.
 * Each desktop frame is 1768 x 1148 (exact 1800:1169 display aspect ratio — zero cropping!).
 */
export const ColdStartScene: React.FC = () => {
  const frame = useCurrentFrame();
  const { fps } = useVideoConfig();
  const t = frame / fps;

  const enter = spring({
    frame,
    fps,
    config: { damping: 22, stiffness: 150, mass: 0.9 },
  });
  const fadeOut = interpolate(frame, [294, 312], [1, 0], {
    extrapolateLeft: "clamp",
    extrapolateRight: "clamp",
  });

  // Both raw clips launch at raw 0.80s; startFrom=24 (0.40s) means launch occurs at video t=0.40s
  const elapsed = Math.max(0, t - 0.4);
  const rustReadySec = 0.9;
  const slackReadySec = 2.95;

  const rustDone = elapsed >= rustReadySec;
  const slackDone = elapsed >= slackReadySec;
  const rustClock = Math.min(elapsed, rustReadySec);
  const slackClock = Math.min(elapsed, slackReadySec);

  const footerOpacity = interpolate(t, [1.8, 2.25], [0, 1], {
    extrapolateLeft: "clamp",
    extrapolateRight: "clamp",
  });

  const leftStatus =
    elapsed < 0.05
      ? "Launching…"
      : elapsed < 1.4
        ? "Loading Electron shell…"
        : slackDone
          ? "Ready in 2.95s"
          : "Hydrating workspace…";

  const rightStatus =
    elapsed < 0.05
      ? "Launching…"
      : rustDone
        ? "Ready in 0.90s · 50ms first paint"
        : "Window painted in 50ms…";

  // Native 4K card dimensions matching exact 1800:1169 display aspect (1768 / 1148 = 1.540)
  const cardWidth = 1768;
  const cardHeight = 1148;

  return (
    <AbsoluteFill style={{ fontFamily: FONT_SANS, opacity: fadeOut }}>
      <WallpaperBackdrop blurPx={28} dimOpacity={0.26} />

      <AbsoluteFill
        style={{
          display: "flex",
          flexDirection: "column",
          alignItems: "center",
          justifyContent: "center",
          padding: "72px 112px",
          transform: `translateY(${interpolate(enter, [0, 1], [28, 0])}px)`,
          opacity: interpolate(enter, [0, 1], [0.2, 1]),
        }}
      >
        <div
          style={{
            fontSize: 40,
            fontWeight: 500,
            color: "rgba(241, 245, 249, 0.86)",
            letterSpacing: "-0.01em",
            marginBottom: 68,
          }}
        >
          Cold start on macOS (Apple M4 Pro)
        </div>

        <div
          style={{
            display: "flex",
            flexDirection: "row",
            gap: 80,
            alignItems: "flex-start",
          }}
        >
          {/* LEFT: Slack */}
          <div style={{ width: cardWidth, display: "flex", flexDirection: "column" }}>
            <div
              style={{
                display: "flex",
                justifyContent: "space-between",
                alignItems: "center",
                marginBottom: 28,
                padding: "0 8px",
              }}
            >
              <div style={{ display: "flex", alignItems: "center", gap: 20 }}>
                <span
                  style={{
                    fontFamily: FONT_DISPLAY,
                    fontSize: 54,
                    fontWeight: 700,
                    color: "#FFFFFF",
                    letterSpacing: "-0.025em",
                  }}
                >
                  Slack
                </span>
                <span style={{ fontSize: 34, fontWeight: 400, color: "rgba(226, 232, 240, 0.72)" }}>
                  Electron
                </span>
                <span
                  style={{
                    fontFamily: FONT_MONO,
                    fontSize: 28,
                    fontWeight: 700,
                    color: "#FCA5A5",
                    backgroundColor: "rgba(248, 113, 113, 0.14)",
                    border: "1.5px solid rgba(248, 113, 113, 0.30)",
                    borderRadius: 14,
                    padding: "6px 18px",
                  }}
                >
                  1.17 GB RAM
                </span>
              </div>
              <div
                style={{
                  fontFamily: FONT_MONO,
                  fontVariantNumeric: "tabular-nums",
                  fontSize: 42,
                  fontWeight: 700,
                  color: slackDone ? "#FCD34D" : "#F8FAFC",
                  backgroundColor: "rgba(15, 17, 23, 0.84)",
                  border: "2px solid rgba(255, 255, 255, 0.14)",
                  borderRadius: 20,
                  padding: "12px 32px",
                  minWidth: 224,
                  textAlign: "center",
                }}
              >
                {slackClock.toFixed(2)}s
              </div>
            </div>

            <div
              style={{
                width: cardWidth,
                height: cardHeight,
                borderRadius: 28,
                overflow: "hidden",
                backgroundColor: "#0d0f14",
                border: "2px solid rgba(255, 255, 255, 0.16)",
                boxShadow: "0 40px 88px rgba(0, 0, 0, 0.48)",
              }}
            >
              <OffthreadVideo
                src={staticFile("slack_cold.mp4")}
                startFrom={24}
                muted
                style={{
                  width: "100%",
                  height: "100%",
                  objectFit: "contain",
                  display: "block",
                }}
              />
            </div>

            <div
              style={{
                marginTop: 32,
                textAlign: "center",
                fontSize: 36,
                fontWeight: 500,
                color: "rgba(226, 232, 240, 0.82)",
              }}
            >
              {leftStatus}
            </div>
          </div>

          {/* RIGHT: Rust Slack */}
          <div style={{ width: cardWidth, display: "flex", flexDirection: "column" }}>
            <div
              style={{
                display: "flex",
                justifyContent: "space-between",
                alignItems: "center",
                marginBottom: 28,
                padding: "0 8px",
              }}
            >
              <div style={{ display: "flex", alignItems: "center", gap: 20 }}>
                <span
                  style={{
                    fontFamily: FONT_DISPLAY,
                    fontSize: 54,
                    fontWeight: 700,
                    color: "#FFFFFF",
                    letterSpacing: "-0.025em",
                  }}
                >
                  Rust Slack
                </span>
                <span style={{ fontSize: 34, fontWeight: 400, color: "rgba(226, 232, 240, 0.78)" }}>
                  Native Rust
                </span>
                <span
                  style={{
                    fontFamily: FONT_MONO,
                    fontSize: 28,
                    fontWeight: 700,
                    color: "#4ADE80",
                    backgroundColor: "rgba(74, 222, 128, 0.14)",
                    border: "1.5px solid rgba(74, 222, 128, 0.32)",
                    borderRadius: 14,
                    padding: "6px 18px",
                  }}
                >
                  70 MB RAM
                </span>
              </div>
              <div
                style={{
                  fontFamily: FONT_MONO,
                  fontVariantNumeric: "tabular-nums",
                  fontSize: 42,
                  fontWeight: 700,
                  color: rustDone ? "#4ADE80" : "#F8FAFC",
                  backgroundColor: rustDone ? "rgba(13, 38, 28, 0.90)" : "rgba(15, 17, 23, 0.84)",
                  border: rustDone
                    ? "2px solid rgba(74, 222, 128, 0.45)"
                    : "2px solid rgba(255, 255, 255, 0.14)",
                  borderRadius: 20,
                  padding: "12px 32px",
                  minWidth: 248,
                  textAlign: "center",
                }}
              >
                {rustClock.toFixed(2)}s{rustDone ? " ✓" : ""}
              </div>
            </div>

            <div
              style={{
                width: cardWidth,
                height: cardHeight,
                borderRadius: 28,
                overflow: "hidden",
                backgroundColor: "#0d0f14",
                border: rustDone
                  ? "3px solid rgba(74, 222, 128, 0.48)"
                  : "2px solid rgba(255, 255, 255, 0.16)",
                boxShadow: "0 40px 88px rgba(0, 0, 0, 0.48)",
              }}
            >
              <OffthreadVideo
                src={staticFile("rust_cold.mp4")}
                startFrom={24}
                muted
                style={{
                  width: "100%",
                  height: "100%",
                  objectFit: "contain",
                  display: "block",
                }}
              />
            </div>

            <div
              style={{
                marginTop: 32,
                textAlign: "center",
                fontSize: 36,
                fontWeight: 600,
                color: rustDone ? "#4ADE80" : "rgba(241, 245, 249, 0.88)",
              }}
            >
              {rightStatus}
            </div>
          </div>
        </div>

        <div
          style={{
            marginTop: 68,
            opacity: footerOpacity,
            backgroundColor: "rgba(15, 17, 23, 0.82)",
            backdropFilter: "blur(32px)",
            border: "2px solid rgba(255, 255, 255, 0.12)",
            borderRadius: 999,
            padding: "20px 48px",
            fontSize: 38,
            fontWeight: 500,
            color: "rgba(248, 250, 252, 0.94)",
            letterSpacing: "-0.01em",
          }}
        >
          Rebuilt from scratch in native Rust — zero Electron, zero WebViews.
        </div>
      </AbsoluteFill>
    </AbsoluteFill>
  );
};
