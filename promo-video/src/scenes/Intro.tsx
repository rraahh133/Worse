import {AbsoluteFill, useCurrentFrame} from "remotion";
import {enter, tween} from "../motion";
import {Rings} from "../parts/Rings";
import {Icon} from "../parts/Ui";
import {Letters} from "../parts/Words";
import {INK, MUTED, SANS, SERIF} from "../theme";

export const Intro = () => {
  const frame = useCurrentFrame();
  return (
    <AbsoluteFill>
      <Rings />
      <AbsoluteFill style={{justifyContent: "center", alignItems: "center", flexDirection: "column"}}>
        <div style={{display: "flex", alignItems: "center", gap: 34 * tween(frame, 34, 24)}}>
          <div style={enter(frame, 8, 24, 0)}>
            <Icon size={136} />
          </div>
          <div style={{width: 760 * tween(frame, 34, 24), fontFamily: SERIF, fontSize: 126, color: INK}}>
            <Letters text="Worse Harness" start={40} step={3} />
          </div>
        </div>
        <div style={{fontFamily: SANS, fontSize: 30, color: MUTED, marginTop: 26, letterSpacing: 1, ...enter(frame, 92)}}>One harness for every coding agent</div>
      </AbsoluteFill>
    </AbsoluteFill>
  );
};
