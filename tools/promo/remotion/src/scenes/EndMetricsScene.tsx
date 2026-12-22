import React from "react";
import {
  AbsoluteFill,
  interpolate,
  spring,
  useCurrentFrame,
  useVideoConfig,
} from "remotion";
import { WallpaperBackdrop } from "../components/WallpaperBackdrop";

const FONT_SANS =
  '-apple-system, BlinkMacSystemFont, "SF Pro Display", "SF Pro Text", system-ui, sans-serif';

interface MetricCard {
  label: string;
  after: string;
  before: string;
  delta: string;
  delayFrames: number;
}

const METRICS: MetricCard[] = [
  { label: "Total RAM (RSS)", after: "70.5 MB", before: "1,172 MB", delta: "16.6× lower", delayFrames: 10 },
  { label: "Physical Footprint", after: "58.0 MB", before: "579 MB", delta: "10.0× lower", delayFrames: 20 },
  { label: "Cold Start (Ready)", after: "0.90 s", before: "2.95 s", delta: "3.3× faster", delayFrames: 30 },
  { label: "Processes / Threads", after: "1 / 9", before: "7 / 131", delta: "14.6× fewer", delayFrames: 40 },
  { label: "Idle CPU", after: "0.0%", before: "2.2%", delta: "Zero wakeups", delayFrames: 50 },
  { label: "App Size", after: "20.8 MB", before: "273 MB", delta: "0 WebViews", delayFrames: 60 },
];

/**
 * Scene 4 (20.00s – 28.50s / 510 frames @ 60fps):
 * All benchmark metrics saved for right here — clean frosted matte dark cards over the user's
 * blurred sunset desktop photo, zero neon glow, holding rock-steady for ~6.6 seconds.
 */
export const EndMetricsScene: React.FC = () => {
  const frame = useCurrentFrame();
  const { fps } = useVideoConfig();

  const fadeIn = interpolate(frame, [0, 22], [0, 1], {
    extrapolateLeft: "clamp",
    extrapolateRight: "clamp",
  });

  const headerSpring = spring({
    frame,
    fps,
    config: { damping: 24, stiffness: 140 },
  });

  const footerSpring = spring({
    frame: Math.max(0, frame - 74),
    fps,
    config: { damping: 24, stiffness: 130 },
  });

  return (
    <AbsoluteFill style={{ fontFamily: FONT_SANS, opacity: fadeIn }}>
      <WallpaperBackdrop blurPx={26} dimOpacity={0.44} />

      <AbsoluteFill
        style={{
          display: "flex",
          flexDirection: "column",
          alignItems: "center",
          justifyContent: "center",
          padding: "56px 120px",
        }}
      >
        {/* Clean editorial headline */}
        <div
          style={{
            textAlign: "center",
            marginBottom: 42,
            transform: `translateY(${interpolate(headerSpring, [0, 1], [14, 0])}px)`,
            opacity: interpolate(headerSpring, [0, 1], [0, 1]),
          }}
        >
          <div
            style={{
              fontSize: 52,
              fontWeight: 700,
              color: "#F8FAFC",
              letterSpacing: "-0.03em",
              lineHeight: 1.15,
            }}
          >
            Slack uses{" "}
            <span style={{ color: "#F87171" }}>1.17 GB</span> of RAM.{" "}
            This one uses{" "}
            <span style={{ color: "#4ADE80" }}>70 MB.</span>
          </div>
          <div
            style={{
              marginTop: 12,
              fontSize: 21,
              fontWeight: 400,
              color: "rgba(226, 232, 240, 0.78)",
            }}
          >
            Measured side-by-side on Apple M4 Pro · macOS
          </div>
        </div>

        {/* 2x3 Clean Matte Frosted Cards (Zero Glow!) */}
        <div
          style={{
            display: "grid",
            gridTemplateColumns: "repeat(3, 516px)",
            gap: 28,
          }}
        >
          {METRICS.map((m) => {
            const s = spring({
              frame: Math.max(0, frame - m.delayFrames),
              fps,
              config: { damping: 22, stiffness: 150 },
            });
            return (
              <div
                key={m.label}
                style={{
                  backgroundColor: "rgba(14, 16, 22, 0.80)",
                  backdropFilter: "blur(24px)",
                  border: "1px solid rgba(255, 255, 255, 0.12)",
                  borderRadius: 18,
                  padding: "24px 28px",
                  height: 224,
                  boxSizing: "border-box",
                  display: "flex",
                  flexDirection: "column",
                  justifyContent: "space-between",
                  boxShadow: "0 14px 36px rgba(0, 0, 0, 0.36)",
                  transform: `translateY(${interpolate(s, [0, 1], [18, 0])}px)`,
                  opacity: interpolate(s, [0, 1], [0, 1]),
                }}
              >
                <div
                  style={{
                    display: "flex",
                    justifyContent: "space-between",
                    alignItems: "center",
                  }}
                >
                  <span
                    style={{
                      fontSize: 17,
                      fontWeight: 500,
                      color: "rgba(203, 213, 225, 0.86)",
                    }}
                  >
                    {m.label}
                  </span>
                  <span
                    style={{
                      fontSize: 14,
                      fontWeight: 600,
                      color: "#4ADE80",
                      backgroundColor: "rgba(74, 222, 128, 0.12)",
                      padding: "4px 11px",
                      borderRadius: 8,
                    }}
                  >
                    {m.delta}
                  </span>
                </div>

                <div
                  style={{
                    fontSize: 58,
                    fontWeight: 700,
                    color: "#FFFFFF",
                    letterSpacing: "-0.03em",
                    lineHeight: 1.0,
                    fontVariantNumeric: "tabular-nums",
                  }}
                >
                  {m.after}
                </div>

                <div
                  style={{
                    fontSize: 18,
                    color: "rgba(148, 163, 184, 0.86)",
                  }}
                >
                  Slack.app:{" "}
                  <span style={{ color: "#F87171", fontWeight: 600 }}>
                    {m.before}
                  </span>
                </div>
              </div>
            );
          })}
        </div>

        {/* Clean Closing Wordmark (lands at ~21.7s, holds rock-steady for ~6.8s!) */}
        <div
          style={{
            marginTop: 44,
            textAlign: "center",
            transform: `translateY(${interpolate(footerSpring, [0, 1], [12, 0])}px)`,
            opacity: interpolate(footerSpring, [0, 1], [0, 1]),
          }}
        >
          <div style={{ display: "flex", alignItems: "baseline", justifyContent: "center", gap: 16 }}>
            <span
              style={{
                fontSize: 40,
                fontWeight: 700,
                color: "#FFFFFF",
                letterSpacing: "-0.025em",
              }}
            >
              fast_slack
            </span>
            <span
              style={{
                fontSize: 23,
                fontWeight: 400,
                color: "rgba(226, 232, 240, 0.86)",
              }}
            >
              · Native Rust · Zero WebViews
            </span>
          </div>
          <div
            style={{
              marginTop: 8,
              fontSize: 18,
              color: "rgba(203, 213, 225, 0.72)",
            }}
          >
            Live messaging &amp; voice huddles powered by Stream
          </div>
        </div>
      </AbsoluteFill>
    </AbsoluteFill>
  );
};
