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

const FONT_SANS =
  '-apple-system, BlinkMacSystemFont, "SF Pro Display", "SF Pro Text", system-ui, sans-serif';
const FONT_MONO = '"SF Mono", ui-monospace, Menlo, monospace';

/**
 * Scene 1 (0.00s – 8.50s / 510 frames @ 60fps):
 * Opens IMMEDIATELY on the real side-by-side cold start of Slack vs fast_slack.
 * Both frames match the exact 1800:1169 display aspect ratio so 100% of the desktop,
 * menu bar, full window, and complete Dock stay visible with zero cropping.
 */
export const ColdStartScene: React.FC = () => {
  const frame = useCurrentFrame();
  const { fps } = useVideoConfig();
  const t = frame / fps;

  // Gentle natural spring entrance on frame 0
  const enter = spring({
    frame,
    fps,
    config: { damping: 22, stiffness: 150, mass: 0.9 },
  });
  const fadeOut = interpolate(frame, [490, 510], [1, 0], {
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

  // Exact 1800 / 1169 = 1.5398 aspect ratio -> 884 x 574 (zero pixel cropping!)
  const cardWidth = 884;
  const cardHeight = 574;

  return (
    <AbsoluteFill style={{ fontFamily: FONT_SANS, opacity: fadeOut }}>
      <WallpaperBackdrop blurPx={14} dimOpacity={0.26} />

      <AbsoluteFill
        style={{
          display: "flex",
          flexDirection: "column",
          alignItems: "center",
          justifyContent: "center",
          padding: "36px 56px",
          transform: `translateY(${interpolate(enter, [0, 1], [14, 0])}px)`,
          opacity: interpolate(enter, [0, 1], [0.2, 1]),
        }}
      >
        {/* Subtle context header */}
        <div
          style={{
            fontSize: 20,
            fontWeight: 500,
            color: "rgba(241, 245, 249, 0.86)",
            letterSpacing: "-0.01em",
            marginBottom: 34,
          }}
        >
          Cold start on macOS (Apple M4 Pro)
        </div>

        {/* Side-by-side full uncropped desktops */}
        <div
          style={{
            display: "flex",
            flexDirection: "row",
            gap: 40,
            alignItems: "flex-start",
          }}
        >
          {/* LEFT: Slack.app */}
          <div style={{ width: cardWidth, display: "flex", flexDirection: "column" }}>
            <div
              style={{
                display: "flex",
                justifyContent: "space-between",
                alignItems: "center",
                marginBottom: 14,
                padding: "0 4px",
              }}
            >
              <div style={{ display: "flex", alignItems: "baseline", gap: 10 }}>
                <span style={{ fontSize: 27, fontWeight: 700, color: "#FFFFFF", letterSpacing: "-0.02em" }}>
                  Slack
                </span>
                <span style={{ fontSize: 19, fontWeight: 400, color: "rgba(226, 232, 240, 0.72)" }}>
                  Electron
                </span>
              </div>
              <div
                style={{
                  fontFamily: FONT_MONO,
                  fontVariantNumeric: "tabular-nums",
                  fontSize: 21,
                  fontWeight: 700,
                  color: slackDone ? "#FCD34D" : "#F8FAFC",
                  backgroundColor: "rgba(15, 17, 23, 0.84)",
                  border: "1px solid rgba(255, 255, 255, 0.14)",
                  borderRadius: 10,
                  padding: "6px 16px",
                  minWidth: 112,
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
                borderRadius: 14,
                overflow: "hidden",
                backgroundColor: "#0d0f14",
                border: "1px solid rgba(255, 255, 255, 0.16)",
                boxShadow: "0 20px 44px rgba(0, 0, 0, 0.48)",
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
                marginTop: 16,
                textAlign: "center",
                fontSize: 18,
                fontWeight: 500,
                color: "rgba(226, 232, 240, 0.82)",
              }}
            >
              {leftStatus}
            </div>
          </div>

          {/* RIGHT: fast_slack */}
          <div style={{ width: cardWidth, display: "flex", flexDirection: "column" }}>
            <div
              style={{
                display: "flex",
                justifyContent: "space-between",
                alignItems: "center",
                marginBottom: 14,
                padding: "0 4px",
              }}
            >
              <div style={{ display: "flex", alignItems: "baseline", gap: 10 }}>
                <span style={{ fontSize: 27, fontWeight: 700, color: "#FFFFFF", letterSpacing: "-0.02em" }}>
                  fast_slack
                </span>
                <span style={{ fontSize: 19, fontWeight: 400, color: "rgba(226, 232, 240, 0.78)" }}>
                  Native Rust
                </span>
              </div>
              <div
                style={{
                  fontFamily: FONT_MONO,
                  fontVariantNumeric: "tabular-nums",
                  fontSize: 21,
                  fontWeight: 700,
                  color: rustDone ? "#4ADE80" : "#F8FAFC",
                  backgroundColor: rustDone ? "rgba(13, 38, 28, 0.90)" : "rgba(15, 17, 23, 0.84)",
                  border: rustDone
                    ? "1px solid rgba(74, 222, 128, 0.45)"
                    : "1px solid rgba(255, 255, 255, 0.14)",
                  borderRadius: 10,
                  padding: "6px 16px",
                  minWidth: 124,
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
                borderRadius: 14,
                overflow: "hidden",
                backgroundColor: "#0d0f14",
                border: rustDone
                  ? "1.5px solid rgba(74, 222, 128, 0.48)"
                  : "1px solid rgba(255, 255, 255, 0.16)",
                boxShadow: "0 20px 44px rgba(0, 0, 0, 0.48)",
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
                marginTop: 16,
                textAlign: "center",
                fontSize: 18,
                fontWeight: 600,
                color: rustDone ? "#4ADE80" : "rgba(241, 245, 249, 0.88)",
              }}
            >
              {rightStatus}
            </div>
          </div>
        </div>

        {/* Clean footer pill */}
        <div
          style={{
            marginTop: 34,
            opacity: footerOpacity,
            backgroundColor: "rgba(15, 17, 23, 0.82)",
            backdropFilter: "blur(16px)",
            border: "1px solid rgba(255, 255, 255, 0.12)",
            borderRadius: 999,
            padding: "10px 24px",
            fontSize: 19,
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
