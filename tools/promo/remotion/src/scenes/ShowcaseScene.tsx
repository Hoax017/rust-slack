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

/**
 * Scene 2 (8.50s – 13.50s / 300 frames @ 60fps):
 * Full 100% uncropped macOS desktop showing fast_slack in crisp Screen Studio style.
 * Zero edges cut off; full menu bar, complete window, complete Dock all cleanly visible.
 */
export const ShowcaseScene: React.FC = () => {
  const frame = useCurrentFrame();
  const { fps } = useVideoConfig();

  const enter = spring({
    frame,
    fps,
    config: { damping: 24, stiffness: 130, mass: 0.9 },
  });
  const fadeIn = interpolate(frame, [0, 18], [0, 1], {
    extrapolateLeft: "clamp",
    extrapolateRight: "clamp",
  });
  const fadeOut = interpolate(frame, [280, 300], [1, 0], {
    extrapolateLeft: "clamp",
    extrapolateRight: "clamp",
  });

  // Gentle organic scale from 0.985 -> 1.005 (whole frame scales uniformly, never clips!)
  const subtleScale = interpolate(frame, [0, 300], [0.988, 1.006], {
    extrapolateLeft: "clamp",
    extrapolateRight: "clamp",
  });

  // Exact 1800 / 1169 = 1.5398 aspect ratio
  const w = 1396;
  const h = 906;

  return (
    <AbsoluteFill style={{ fontFamily: FONT_SANS, opacity: fadeIn * fadeOut }}>
      <WallpaperBackdrop blurPx={14} dimOpacity={0.22} />

      <AbsoluteFill
        style={{
          display: "flex",
          flexDirection: "column",
          alignItems: "center",
          justifyContent: "center",
          gap: 24,
        }}
      >
        <div
          style={{
            width: w,
            height: h,
            borderRadius: 14,
            overflow: "hidden",
            backgroundColor: "#0d0f14",
            border: "1px solid rgba(255, 255, 255, 0.15)",
            boxShadow: "0 24px 56px rgba(0, 0, 0, 0.52)",
            transform: `scale(${subtleScale}) translateY(${interpolate(enter, [0, 1], [12, 0])}px)`,
          }}
        >
          <OffthreadVideo
            src={staticFile("rust_cold.mp4")}
            startFrom={180} // 3.0s into raw clip — fully hydrated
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
            backgroundColor: "rgba(15, 17, 23, 0.82)",
            backdropFilter: "blur(16px)",
            border: "1px solid rgba(255, 255, 255, 0.12)",
            borderRadius: 999,
            padding: "9px 24px",
            fontSize: 18,
            fontWeight: 500,
            color: "rgba(248, 250, 252, 0.92)",
            letterSpacing: "-0.01em",
          }}
        >
          Native Rust · GPUI Metal · 120fps scrolling
        </div>
      </AbsoluteFill>
    </AbsoluteFill>
  );
};
