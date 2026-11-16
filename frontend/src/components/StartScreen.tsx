import logo from "../../../assets/brand/icons/logo-128.png";
import { AlertIcon } from "./Icons";

interface StartScreenProps {
  busy: boolean;
  error: string | null;
  canOpenExample: boolean;
  onOpenProject: () => void;
  onOpenExample: () => void;
}

const LAYOUT = [
  ["project.yaml", "项目身份与描述"],
  ["code/", "实现与测试"],
  ["papers/", "论文与出处"],
  ["theory/", "理论正文"],
  ["experiments/", "实验脚本与记录"],
  ["research/", "研究目标与笔记"],
  ["data/", "本地数据"],
];

export function StartScreen({
  busy,
  error,
  canOpenExample,
  onOpenProject,
  onOpenExample,
}: StartScreenProps) {
  return (
    <main className="start-screen">
      <section className="start-copy">
        <div className="start-brand">
          <img className="start-logo" src={logo} alt="" />
          <span>Heron</span>
        </div>
        <h1>打开一个本地研究项目</h1>
        <p className="start-lead">
          理论、代码与实验证据，留在一个属于你的项目文件夹里。
        </p>
        <p className="start-body">
          Heron 读取固定布局的本地项目：源码、论文、理论、实验记录与本地
          Agent 会话都围绕同一个文件夹工作。阅读不依赖云端，项目文件始终可直接打开。
        </p>
        <div className="start-actions">
          <button
            className="primary-button"
            type="button"
            onClick={onOpenProject}
            disabled={busy}
          >
            打开项目
          </button>
          {canOpenExample ? (
            <button
              className="secondary-button"
              type="button"
              onClick={onOpenExample}
              disabled={busy}
            >
              打开 DDPM 2D 示例
            </button>
          ) : null}
        </div>
        {busy ? <p className="start-status">正在读取项目…</p> : null}
        {error ? (
          <p className="inline-error" role="alert">
            <AlertIcon size={16} />
            {error}
          </p>
        ) : null}
        <p className="start-scope">
          当前可用：项目文件浏览、只读代码与理论、本地 ACP Agent。
          代码关联、项目运行与文件编辑尚未接入，界面会照实标注。
        </p>
      </section>
      <aside className="project-map" aria-label="项目目录结构">
        <p className="map-title">项目布局</p>
        <ul>
          {LAYOUT.map(([name, description]) => (
            <li key={name}>
              <span className="map-name">{name}</span>
              <span className="map-description">{description}</span>
            </li>
          ))}
        </ul>
        <p className="map-note">
          Heron 只读取这个文件夹；不会把项目上传到远端。
        </p>
      </aside>
    </main>
  );
}
