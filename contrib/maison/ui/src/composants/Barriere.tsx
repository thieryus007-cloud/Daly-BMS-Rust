import { Component, type ReactNode } from 'react';

/** Une panne d'affichage reste dans sa carte ou dans son écran. */
export class Barriere extends Component<{ children: ReactNode; ecran?: boolean }, { panne: boolean }> {
  state = { panne: false };
  static getDerivedStateFromError() { return { panne: true }; }
  componentDidCatch(e: unknown) { console.error(e); }
  render() {
    if (!this.state.panne) return this.props.children;
    return (
      <div className="vide" role="alert">
        <span>{this.props.ecran ? 'Cet écran n’a pas pu s’afficher.' : 'Cette partie n’a pas pu s’afficher.'}</span>
        <button className="btn" onClick={() => (this.props.ecran ? location.reload() : this.setState({ panne: false }))}>Réessayer</button>
      </div>
    );
  }
}
