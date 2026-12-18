# Kheru

Write PowerPoint presentations from JSON.

*Kheru* is Egyptian for voice. A person whose word was believed was called
*maa-kheru*, true of voice.

An AI agent, or any other program, describes a presentation as JSON: slides,
layouts, text, pictures, charts, notes. Kheru checks it, says exactly what is
wrong and what does not fit on a slide, and writes a PPTX file that people can
go on editing in PowerPoint.

- **Rust only.** A library and a small command line program. No browser, no
  JavaScript, no external program.
- **Few dependencies.**
- **Safe with hostile input.** Nothing in the input is executed. No network, no
  files beyond those handed over, and limits everywhere.

Kheru is at its very beginning. What works is ticked in the
[roadmap](docs/ROADMAP.md).
