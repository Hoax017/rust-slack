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
 * Scene 2 (8.00s – 12.50s / 270 frames @ 60fps, True 4K 3840x2160):
 * Full 100% uncropped Retina macOS desktop showing Rust Slack with Neevash & Deven's X avatars,
 * inline Activity Monitor image attachment, and Slack-style "A huddle happened" card.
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
  const fadeOut = interpolate(frame, [340, 360], [1, 0], {
    extrapolateLeft: "clamp",
    extrapolateRight: "clamp",
  });

  const subtleScale = interpolate(frame, [0, 360], [0.992, 1.004], {
    extrapolateLeft: "clamp",
    extrapolateRight: "clamp",
  });

  // Exact 1350:890 (2700x1780 full Retina) window aspect ratio — zero clipped pixels, zero desktop clutter!
  const w = 2700;
  const h = 1780;

  return (
    <AbsoluteFill style={{ fontFamily: FONT_SANS, opacity: fadeIn * fadeOut }}>
      <WallpaperBackdrop blurPx={22} dimOpacity={0.20} />

      <AbsoluteFill
        style={{
          display: "flex",
          flexDirection: "column",
          alignItems: "center",
          justifyContent: "center",
          gap: 48,
        }}
      >
        <div
          style={{
            width: w,
            height: h,
            borderRadius: 26,
            overflow: "hidden",
            backgroundColor: "#131a38",
            border: "2px solid rgba(255, 255, 255, 0.16)",
            boxShadow: "0 48px 112px rgba(0, 0, 0, 0.56)",
            transform: `scale(${subtleScale}) translateY(${interpolate(enter, [0, 1], [24, 0])}px)`,
          }}
        >
          <OffthreadVideo
            src={staticFile("rust_tour.mp4")}
            startFrom={0} // Real 120Hz smooth scroll up -> down + live Canvas pane!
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
            backdropFilter: "blur(32px)",
            border: "2px solid rgba(255, 255, 255, 0.12)",
            borderRadius: 999,
            padding: "18px 48px",
            fontSize: 36,
            fontWeight: 500,
            color: "rgba(248, 250, 252, 0.92)",
            letterSpacing: "-0.01em",
          }}
        >
          Rust Slack · GPUI Metal · 120fps scrolling
        </div>
      </AbsoluteFill>
    </AbsoluteFill>
  );
};
