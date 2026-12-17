import { Typography } from 'antd';
import React from 'react';

import { JournalTable } from '../composants/JournalTable';

export const Journal: React.FC<{ automatisme?: string }> = ({ automatisme }) => (
  <div className="hr-cadre">
    <Typography.Title level={4}>Journal des exécutions</Typography.Title>
    <Typography.Paragraph type="secondary">
      Une ligne par déclenchement, avec la décision des garde-fous pour chaque action : <b>observation</b> = rien
      n’est envoyé, <b>envoyée</b> = commande transmise à l’appareil, <b>ignorée</b> = déjà dans l’état demandé ou
      appareil indisponible, <b>refusée</b> = objet non autorisé ou protégé. Journal gardé 30 jours.
    </Typography.Paragraph>
    <JournalTable automatisme={automatisme} choix />
  </div>
);
