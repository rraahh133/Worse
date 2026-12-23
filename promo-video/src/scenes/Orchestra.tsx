import {AbsoluteFill, useCurrentFrame} from "remotion";
import {enter, tween} from "../motion";
import {Comet} from "../parts/Comet";
import {Card, Headline} from "../parts/Ui";
import {MONO, MUTED, useTheme} from "../theme";

const TEAM = [
  {name: "DeepSeek", task: "Rewrite hub path claiming", step: "edit src/core/hub.rs", top: 300},
  {name: "DeepSeek", task: "Backfill claim_paths tests", step: "cargo check -p harness-core", top: 500},
  {name: "Codex", task: "Port shell runner to tokio", step: "cargo test", top: 700},
  {name: "Claude Code", task: "Review the diff", step: "read 14 files", top: 900},
];

export const Orchestra = () => {
  const frame = useCurrentFrame();
  const theme = useTheme();
  return (
    <AbsoluteFill>
      <Headline title="Agents that delegate to agents" sub="Watch the whole team work, live" top={70} />
      <svg width={1920} height={1080} style={{position: "absolute"}}>
        {TEAM.map((member, i) => {
          const drawn = tween(frame, 40 + i * 18, 28);
          return <path key={member.task} d={`M 700 620 C 900 620, 880 ${member.top + 75}, 1080 ${member.top + 75}`} fill="none" stroke={theme.accent} strokeWidth={3} pathLength={1} strokeDasharray="1" strokeDashoffset={1 - drawn} opacity={0.7} />;
        })}
      </svg>
      <Card style={{left: 180, top: 500, width: 520, height: 240, borderColor: theme.accent, ...enter(frame, 14, 22, 40)}}>
        <div style={{padding: 36}}>
          <div style={{fontSize: 36, fontWeight: 600}}>Orchestrator</div>
          <div style={{fontSize: 23, color: theme.accent, marginTop: 8}}>Claude Code</div>
          <div style={{fontSize: 25, color: MUTED, marginTop: 26, lineHeight: 1.45}}>Split the hub into smaller modules and keep the tests green</div>
        </div>
      </Card>
      {TEAM.map((member, i) => {
        const start = 56 + i * 18;
        const done = tween(frame, start + 20, 150 + i * 14);
        return (
          <Card key={member.task} style={{left: 1080, top: member.top, width: 660, height: 150, ...enter(frame, start, 20, 30)}}>
            <div style={{padding: "22px 30px"}}>
              <div style={{display: "flex", justifyContent: "space-between", fontSize: 28, fontWeight: 600}}>
                <span>{member.name}</span>
                <span style={{fontSize: 21, color: done > 0.98 ? theme.accent : MUTED}}>{done > 0.98 ? "Done" : "Running"}</span>
              </div>
              <div style={{fontSize: 22, marginTop: 6}}>{member.task}</div>
              <div style={{height: 6, borderRadius: 3, marginTop: 12, background: "rgba(255,255,255,0.1)"}}>
                <div style={{height: 6, borderRadius: 3, width: `${done * 100}%`, background: theme.accent}} />
              </div>
              <div style={{fontFamily: MONO, fontSize: 17, color: MUTED, marginTop: 9}}>{member.step}</div>
            </div>
          </Card>
        );
      })}
      {TEAM.map((member, i) => (
        <Comet key={member.task} start={46 + i * 18} length={26} from={[700, 620]} via={[890, (620 + member.top + 75) / 2]} to={[1080, member.top + 75]} />
      ))}
    </AbsoluteFill>
  );
};
