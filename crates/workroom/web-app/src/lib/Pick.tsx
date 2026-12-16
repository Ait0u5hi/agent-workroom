import { createElement, type SelectHTMLAttributes } from "react";

// A list to choose from: the browser's own select list, drawn in the page's colours where the browser can
// (appearance: base-select), with a line of help under each choice and a check by the chosen one. Elsewhere (Firefox
// today) it is the browser's plain list of the short names. `options` are [value, label, help].
export type Option = [value: string, label: string, help?: string];
const BASE_SELECT = typeof CSS !== "undefined" && !!CSS.supports?.("appearance", "base-select");

export function Pick({ options, className, ...rest }: { options: Option[] } & SelectHTMLAttributes<HTMLSelectElement>) {
  return (
    <select {...rest} className={`pick${className ? ` ${className}` : ""}`}>
      {BASE_SELECT ? <button type="button" className="pick-button" tabIndex={-1}>{createElement("selectedcontent")}</button> : null}
      {options.map(([value, label, help]) => (
        <option key={value} value={value}>
          {BASE_SELECT ? <><span className="opt-label">{label}</span>{help ? <span className="opt-help">{help}</span> : null}</> : label}
        </option>
      ))}
    </select>
  );
}
