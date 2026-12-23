import {AbsoluteFill, Img, staticFile, useCurrentFrame} from "remotion";
import {enter} from "../motion";
import {Rings} from "../parts/Rings";
import {Letters} from "../parts/Words";
import {INK, MUTED, SANS, SERIF, useTheme} from "../theme";

export const Outro = () => {
  const frame = useCurrentFrame();
  const theme = useTheme();
  return (
    <AbsoluteFill>
      <Rings />
      <AbsoluteFill style={{justifyContent: "center", alignItems: "center", flexDirection: "column", color: INK}}>
        <div style={enter(frame, 4, 24)}>
          <Img src={staticFile("mascot.svg")} style={{width: 190, height: 190}} />
        </div>
        <div style={{fontFamily: SERIF, fontSize: 124, marginTop: 10}}>
          <Letters text="Worse Harness" start={12} />
        </div>
        <div style={{fontFamily: SANS, fontSize: 34, marginTop: 6, ...enter(frame, 48)}}>Every coding agent. One window.</div>
        <div style={{fontFamily: SANS, fontSize: 28, fontWeight: 600, marginTop: 40, padding: "18px 38px", borderRadius: 16, background: theme.accent, color: "#0a0c08", ...enter(frame, 62)}}>github.com/rraahh133/Worse</div>
        <div style={{fontFamily: SANS, fontSize: 24, color: INK, marginTop: 24, textShadow: "0 2px 12px #000", ...enter(frame, 74)}}>Windows · macOS · Linux · Open source, Apache-2.0</div>
      </AbsoluteFill>
    </AbsoluteFill>
  );
};
