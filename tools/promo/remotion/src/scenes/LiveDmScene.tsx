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
 * Scene 3 (13.50s – 20.00s / 390 frames @ 60fps):
 * Full 100% uncropped desktop showing two real native Rust processes side-by-side:
 * Neevash (@neevash) and Deven (@d3xvn) exchanging live messages and reactions.
 */
export const LiveDmScene: React.FC = () => {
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
  const fadeOut = interpolate(frame, [370, 390], [1, 0], {
    extrapolateLeft: "clamp",
    extrapolateRight: "clamp",
  });
  const noteOpacity = interpolate(frame, [45, 75], [0, 1], {
    extrapolateLeft: "clamp",
    extrapolateRight: "clamp",
  });

  // Exact 1800 / 1169 = 1.5398 aspect ratio -> 1368 x 888 (zero cropping!)
  const w = 1368;
  const h = 888;

  return (
    <AbsoluteFill style={{ fontFamily: FONT_SANS, opacity: fadeIn * fadeOut }}>
      <WallpaperBackdrop blurPx={14} dimOpacity={0.22} />

      <AbsoluteFill
        style={{
          display: "flex",
          flexDirection: "column",
          alignItems: "center",
          justifyContent: "center",
          gap: 16,
          transform: `translateY(${interpolate(enter, [0, 1], [10, 0])}px)`,
        }}
      >
        {/* Clean subtle identity pills aligned above left & right windows */}
        <div
          style={{
            width: w,
            display: "flex",
            justifyContent: "space-around",
            alignItems: "center",
          }}
        >
          <div
            style={{
              backgroundColor: "rgba(15, 17, 23, 0.82)",
              backdropFilter: "blur(16px)",
              border: "1px solid rgba(255, 255, 255, 0.12)",
              borderRadius: 999,
              padding: "6px 18px",
              fontSize: 17,
              color: "#FFFFFF",
              fontWeight: 600,
            }}
          >
            Neevash{" "}
            <span style={{ color: "rgba(203, 213, 225, 0.78)", fontWeight: 400 }}>
              @neevash
            </span>
          </div>
          <div
            style={{
              backgroundColor: "rgba(15, 17, 23, 0.82)",
              backdropFilter: "blur(16px)",
              border: "1px solid rgba(255, 255, 255, 0.12)",
              borderRadius: 999,
              padding: "6px 18px",
              fontSize: 17,
              color: "#FFFFFF",
              fontWeight: 600,
            }}
          >
            Deven{" "}
            <span style={{ color: "rgba(203, 213, 225, 0.78)", fontWeight: 400 }}>
              @d3xvn
            </span>
          </div>
        </div>

        {/* Full uncropped 60fps capture of both live Rust windows */}
        <div
          style={{
            width: w,
            height: h,
            borderRadius: 14,
            overflow: "hidden",
            backgroundColor: "#0d0f14",
            border: "1px solid rgba(255, 255, 255, 0.15)",
            boxShadow: "0 24px 56px rgba(0, 0, 0, 0.52)",
          }}
        >
          <OffthreadVideo
            src={staticFile("two_client_dm.mp4")}
            startFrom={30} // 0.50s -> 7.00s captures both live messages & reactions
            muted
            style={{
              width: "100%",
              height: "100%",
              objectFit: "contain",
              display: "block",
            }}
          />
        </div>

        {/* Quiet, understated detail — not a centerpiece */}
        <div
          style={{
            opacity: noteOpacity,
            backgroundColor: "rgba(15, 17, 23, 0.80)",
            backdropFilter: "blur(16px)",
            border: "1px solid rgba(255, 255, 255, 0.11)",
            borderRadius: 999,
            padding: "8px 22px",
            fontSize: 17,
            fontWeight: 500,
            color: "rgba(241, 245, 249, 0.90)",
          }}
        >
          Live working chat &amp; calling{" "}
          <span style={{ color: "rgba(203, 213, 225, 0.72)", fontWeight: 400 }}>
            · Stream Chat
          </span>
        </div>
      </AbsoluteFill>
    </AbsoluteFill>
  );
};
