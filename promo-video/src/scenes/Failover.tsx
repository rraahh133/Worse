import {AbsoluteFill, useCurrentFrame} from "remotion";
import {enter, tween} from "../motion";
import {Comet} from "../parts/Comet";
import {Card, Headline} from "../parts/Ui";
import {MONO, MUTED, useTheme} from "../theme";

const Agent = ({left, name, state, color, lit, delay}: {left: number; name: string; state: string; color: string; lit: number; delay: number}) => {
  const frame = useCurrentFrame();
  return (
    <Card style={{left, top: 340, width: 620, height: 450, borderColor: lit > 0.5 ? color : undefined, ...enter(frame, delay, 22, 50)}}>
      <div style={{padding: 40}}>
        <div style={{display: "flex", alignItems: "center", gap: 18, fontSize: 40, fontWeight: 600}}>
          <span style={{width: 18, height: 18, borderRadius: 9, background: color}} />
          {name}
        </div>
        <div style={{marginTop: 22, fontSize: 26, color}}>{state}</div>
        <div style={{marginTop: 34, fontFamily: MONO, fontSize: 22, lineHeight: 2.1, color: MUTED, opacity: 0.35 + lit * 0.65}}>
          <div>Read src/auth.rs</div>
          <div>Edit src/auth.rs</div>
          <div>cargo test -p harness-remote</div>
        </div>
      </div>
    </Card>
  );
};

export const Failover = () => {
  const frame = useCurrentFrame();
  const theme = useTheme();
  const hit = tween(frame, 70, 12);
  const moved = tween(frame, 132, 18);
  return (
    <AbsoluteFill>
      <Headline title="Hit a usage limit? Keep going." sub="The session moves to the next agent, transcript intact" />
      <Agent left={230} name="Claude Code" state={hit > 0.5 ? "Usage limit reached" : "Working…"} color={hit > 0.5 ? "#ff8a5c" : theme.accent} lit={1 - hit} delay={12} />
      <Agent left={1070} name="Codex" state={moved > 0.5 ? "Continuing the same session" : "Standing by"} color={moved > 0.5 ? theme.accent : "#6b7077"} lit={moved} delay={20} />
      <Comet start={102} length={34} from={[850, 560]} via={[960, 300]} to={[1070, 560]} />
      <Comet start={110} length={34} from={[850, 620]} via={[960, 880]} to={[1070, 620]} />
      <div style={{position: "absolute", top: 860, width: 1920, display: "flex", justifyContent: "center"}}>
        <Card style={{position: "relative", padding: "20px 40px", fontSize: 28, ...enter(frame, 160)}}>
          You set the order: Claude accounts, Codex, Antigravity, API models
        </Card>
      </div>
    </AbsoluteFill>
  );
};
