import { createRoot } from 'react-dom/client';
import './styles/jetons.css';
import './styles/base.css';
import './styles/structure.css';
import './styles/composants.css';
import './styles/ecrans.css';
import './styles/musique.css';
import './styles/systeme.css';
import { App } from './App';
import { surveillerOnglet } from './crochets';
import { demarrerAnnonces } from './gestes';
import { demarrerRoutes } from './routes';
import { demarrerTheme } from './theme';

demarrerTheme();
demarrerRoutes();
surveillerOnglet();
demarrerAnnonces();
createRoot(document.getElementById('racine')!).render(<App />);
