import React from "react";
import {
  AbsoluteFill,
  interpolate,
  spring,
  useCurrentFrame,
  useVideoConfig,
} from "remotion";
import { WallpaperBackdrop } from "../components/WallpaperBackdrop";
import { FONT_DISPLAY, FONT_MONO, FONT_SANS } from "../fonts";

interface MetricCard {
  label: string;
  after: string;
  before: string;
  delta: string;
  delayFrames: number;
}

const METRICS: MetricCard[] = [
  { label: "Total RAM (RSS)", after: "70.5 MB", before: "1,172 MB", delta: "16.6× lower", delayFrames: 10 },
  { label: "Physical Footprint", after: "58.0 MB", before: "579 MB", delta: "10.0× lower", delayFrames: 18 },
  { label: "Cold Start (Ready)", after: "0.90 s", before: "2.95 s", delta: "3.3× faster", delayFrames: 26 },
  { label: "Processes / Threads", after: "1 / 9", before: "7 / 131", delta: "14.6× fewer", delayFrames: 34 },
  { label: "Idle CPU", after: "0.0%", before: "2.2%", delta: "Zero wakeups", delayFrames: 42 },
  { label: "App Size", after: "20.8 MB", before: "273 MB", delta: "0 WebViews", delayFrames: 50 },
];

/**
 * Scene 4 (18.00s – 25.50s / 450 frames @ 60fps, True 4K 3840x2160):
 * Ultra-clean, uncluttered Before/After metrics screen over the user's blurred sunset photo.
 * Zero extra bottom footer clutter — just the punchy headline and 6 crisp cards holding ~6.2s.
 */
export const EndMetricsScene: React.FC = () => {
  const frame = useCurrentFrame();
  const { fps } = useVideoConfig();

  const fadeIn = interpolate(frame, [0, 20], [0, 1], {
    extrapolateLeft: "clamp",
    extrapolateRight: "clamp",
  });

  const headerSpring = spring({
    frame,
    fps,
    config: { damping: 24, stiffness: 140 },
  });

  return (
    <AbsoluteFill style={{ fontFamily: FONT_SANS, opacity: fadeIn }}>
      <WallpaperBackdrop blurPx={52} dimOpacity={0.44} />

      <AbsoluteFill
        style={{
          display: "flex",
          flexDirection: "column",
          alignItems: "center",
          justifyContent: "center",
          padding: "120px 240px",
        }}
      >
        <div
          style={{
            textAlign: "center",
            marginBottom: 104,
            transform: `translateY(${interpolate(headerSpring, [0, 1], [28, 0])}px)`,
            opacity: interpolate(headerSpring, [0, 1], [0, 1]),
          }}
        >
          <div
            style={{
              fontFamily: FONT_DISPLAY,
              fontSize: 108,
              fontWeight: 700,
              color: "#F8FAFC",
              letterSpacing: "-0.03em",
              lineHeight: 1.15,
            }}
          >
            Slack uses{" "}
            <span style={{ color: "#F87171" }}>1.17 GB</span> of RAM.{" "}
            Rust Slack uses{" "}
            <span style={{ color: "#4ADE80" }}>70 MB.</span>
          </div>
          <div
            style={{
              marginTop: 26,
              fontSize: 42,
              fontWeight: 400,
              color: "rgba(226, 232, 240, 0.78)",
            }}
          >
            Measured side-by-side on Apple M4 Pro · Native Rust · Zero WebViews
          </div>
        </div>

        <div
          style={{
            display: "grid",
            gridTemplateColumns: "repeat(3, 1040px)",
            gap: 60,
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
                  backdropFilter: "blur(48px)",
                  border: "2px solid rgba(255, 255, 255, 0.12)",
                  borderRadius: 36,
                  padding: "52px 58px",
                  height: 464,
                  boxSizing: "border-box",
                  display: "flex",
                  flexDirection: "column",
                  justifyContent: "space-between",
                  boxShadow: "0 28px 72px rgba(0, 0, 0, 0.36)",
                  transform: `translateY(${interpolate(s, [0, 1], [36, 0])}px)`,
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
                      fontSize: 34,
                      fontWeight: 500,
                      color: "rgba(203, 213, 225, 0.86)",
                    }}
                  >
                    {m.label}
                  </span>
                  <span
                    style={{
                      fontFamily: FONT_MONO,
                      fontSize: 26,
                      fontWeight: 700,
                      color: "#4ADE80",
                      backgroundColor: "rgba(74, 222, 128, 0.12)",
                      padding: "8px 22px",
                      borderRadius: 16,
                    }}
                  >
                    {m.delta}
                  </span>
                </div>

                <div
                  style={{
                    fontFamily: FONT_DISPLAY,
                    fontSize: 120,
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
                    fontSize: 36,
                    color: "rgba(148, 163, 184, 0.86)",
                  }}
                >
                  Slack.app:{" "}
                  <span style={{ fontFamily: FONT_MONO, color: "#F87171", fontWeight: 700 }}>
                    {m.before}
                  </span>
                </div>
              </div>
            );
          })}
        </div>
      </AbsoluteFill>
    </AbsoluteFill>
  );
};
