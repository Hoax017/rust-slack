import React from "react";
import { Composition, Still } from "remotion";
import { FastSlackLaunch } from "./FastSlackLaunch";
import { FastSlackThumbnail } from "./FastSlackThumbnail";

export const RemotionRoot: React.FC = () => {
  return (
    <>
      <Composition
        id="FastSlackLaunch"
        component={FastSlackLaunch}
        durationInFrames={1530} // 25.50s @ 60fps
        fps={60}
        width={3840} // True 4K UHD!
        height={2160}
      />
      <Still
        id="FastSlackThumbnail"
        component={FastSlackThumbnail}
        width={3840}
        height={2160}
      />
    </>
  );
};
