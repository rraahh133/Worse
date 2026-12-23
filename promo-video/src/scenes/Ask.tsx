import {AbsoluteFill, useCurrentFrame} from "remotion";
import {enter, tween} from "../motion";
import {Comet} from "../parts/Comet";
import {Card, Icon} from "../parts/Ui";
import {Letters} from "../parts/Words";
import {INK, MUTED, SERIF, useTheme} from "../theme";

const PROMPT = "Why run only one coding agent?";

export const Ask = () => {
  const frame = useCurrentFrame();
  const theme = useTheme();
  const typed = PROMPT.slice(0, Math.max(0, Math.floor((frame - 36) / 2)));
  const open = tween(frame, 8, 24);
  return (
    <AbsoluteFill>
      <div style={{position: "absolute", top: 270, width: 1920, display: "flex", justifyContent: "center", alignItems: "center", gap: 22, fontFamily: SERIF, fontSize: 70, color: INK}}>
        <div style={enter(frame, 82)}>
          <Icon size={70} />
        </div>
        <Letters text="Good evening, builder" start={88} step={1.5} />
      </div>
      <Card style={{left: 420, top: 410, width: 1080, height: 240, opacity: open, transform: `scaleX(${0.6 + open * 0.4})`}}>
        <div style={{padding: "34px 40px", fontSize: 38}}>
          {typed}
          <span style={{display: "inline-block", width: 3, height: 40, marginLeft: 4, verticalAlign: "middle", background: theme.accent, opacity: Math.floor(frame / 15) % 2 ? 0.2 : 1}} />
        </div>
        <div style={{position: "absolute", left: 40, bottom: 30, fontSize: 40, color: MUTED}}>+</div>
        <div style={{position: "absolute", right: 130, bottom: 40, fontSize: 24, color: MUTED}}>Claude Code ⌄</div>
        <div style={{position: "absolute", right: 34, bottom: 24, width: 68, height: 68, borderRadius: 18, background: theme.accent, color: "#0a0c08", fontSize: 36, display: "flex", justifyContent: "center", alignItems: "center", transform: `scale(${1 - 0.14 * (tween(frame, 130, 5) - tween(frame, 136, 10))})`}}>↑</div>
      </Card>
      <div style={{position: "absolute", top: 690, width: 1920, display: "flex", justifyContent: "center", gap: 18}}>
        {["Code", "Agents", "Terminal", "Git", "Browser"].map((label, i) => (
          <Card key={label} style={{position: "relative", padding: "14px 30px", fontSize: 24, borderRadius: 14, ...enter(frame, 104 + i * 5)}}>
            {label}
          </Card>
        ))}
      </div>
      <Comet start={2} length={26} from={[-80, 180]} via={[380, 700]} to={[960, 410]} />
      <Comet start={8} length={26} from={[2000, 900]} via={[1500, 250]} to={[960, 650]} />
    </AbsoluteFill>
  );
};
